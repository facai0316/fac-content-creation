//! 写作循环（05 阶段）：定稿抽取的入库闸口、自动入账与撤销、收件箱、作战图写前检查。
//!
//! 闸口顺序（每条抽取提案）：
//! 1. 原句核对：evidence 去空白后能在定稿正文里找到，且不少于 8 字；
//! 2. 屏蔽检查：去重键在 book.codex_options.suppressed_keys 里 → 丢弃；
//! 3. 去重：与待确认队列（名字归一键）、已入账流水（id 归一键）重复 → 丢弃；
//! 4. 分类：新增类（事实/状态/剧情线推进/章摘要/时间线）直接入账并写反向操作；
//!    其余（新实体/新建剧情线/关闭类/修改类）进待确认队列。
//!    实体解析失败的自动入账降级为待确认提案。

use std::collections::BTreeSet;

use rusqlite::Connection;
use serde_json::{json, Value};

use super::{insert_proposal_record, normalize_and_validate, proposal_dup_key, to_proposal_dto, InsertOutcome};
use crate::shared::dto::{CodexInboxGroupDto, CodexLedgerEntryDto, CodexProposalDto, CodexProposalPayload};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::codex::{self, range};
use crate::store::codex::ledger::{self, LedgerRecord};

/// 某章未处理超过这个章数后，收件箱折叠为「待查」。
const STALE_CHAPTERS: i64 = 10;

// ---------- 原句核对 ----------

/// 去掉全部空白字符。
fn strip_ws(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// 原句核对：evidence 去空白后能在正文里找到；少于 8 字直接不合格。
pub fn verify_evidence(evidence: &str, content: &str) -> bool {
    let trimmed = evidence.trim();
    if trimmed.chars().count() < 8 {
        return false;
    }
    strip_ws(content).contains(&strip_ws(trimmed))
}

// ---------- 去重键（05 语义：解析到 id 用 id） ----------

/// 规范化文本：修剪 + 转小写 + 去空白。
fn norm_text(text: &str) -> String {
    strip_ws(text.trim().to_lowercase().as_str())
}

/// 解析实体：命中返回 id，否则回退名字（新实体提案还没有 id）。
fn entity_key(conn: &Connection, book_id: &str, name: &str) -> AppResult<String> {
    if name.trim().is_empty() {
        return Ok(String::new());
    }
    Ok(codex::find_entity_by_name(conn, book_id, name)?
        .map(|entity| entity.id)
        .unwrap_or_else(|| name.trim().to_lowercase()))
}

/// 05 阶段去重键：同键提案只入一次账 / 只进一次队列。
pub fn proposal_dedup_key(
    conn: &Connection,
    book_id: &str,
    payload: &CodexProposalPayload,
) -> AppResult<String> {
    match payload {
        CodexProposalPayload::Fact { entity_name, slot, text, .. } => Ok(format!(
            "fact|{}|{}|{}",
            entity_key(conn, book_id, entity_name)?,
            norm_text(slot.as_deref().unwrap_or("")),
            norm_text(text)
        )),
        CodexProposalPayload::State { entity_name, key, from_chapter, .. } => {
            let source = if *from_chapter > 0 {
                codex::chapter_id_at_order(conn, book_id, *from_chapter)?.unwrap_or_default()
            } else {
                String::new()
            };
            Ok(format!(
                "state|{}|{}|{}",
                entity_key(conn, book_id, entity_name)?,
                key.trim().to_lowercase(),
                source
            ))
        }
        CodexProposalPayload::Relation { from_name, to_name, relation, .. } => {
            let (from, to) = (
                entity_key(conn, book_id, from_name)?,
                entity_key(conn, book_id, to_name)?,
            );
            let (lo, hi) = if from <= to { (from, to) } else { (to, from) };
            Ok(format!("relation|{lo}|{hi}|{}", norm_text(relation)))
        }
        CodexProposalPayload::Thread { title, .. } => Ok(format!("thread|{}", norm_text(title))),
        CodexProposalPayload::ThreadBeat { title, chapter, .. } => {
            let thread_id = codex::list_threads(conn, book_id)?
                .into_iter()
                .find(|thread| thread.title.trim().to_lowercase() == norm_text(title))
                .map(|thread| thread.id)
                .unwrap_or_else(|| norm_text(title));
            let source = if *chapter > 0 {
                codex::chapter_id_at_order(conn, book_id, *chapter)?.unwrap_or_default()
            } else {
                String::new()
            };
            Ok(format!("thread_beat|{thread_id}|{source}"))
        }
        CodexProposalPayload::Summary { chapter, .. } | CodexProposalPayload::Timeline { chapter, .. } => {
            let source = if *chapter > 0 {
                codex::chapter_id_at_order(conn, book_id, *chapter)?.unwrap_or_default()
            } else {
                String::new()
            };
            Ok(format!("{}/{}", if matches!(payload, CodexProposalPayload::Summary { .. }) { "summary" } else { "timeline" }, source))
        }
        CodexProposalPayload::Entity { name, .. } => Ok(format!("entity|{}", norm_text(name))),
        // 关闭类与修改类不自动入账，只参与待确认队列去重（名字归一键）。
        _ => Ok(String::new()),
    }
}

// ---------- 屏蔽（以后不要再提） ----------

fn read_suppressed_keys(conn: &Connection, book_id: &str) -> AppResult<BTreeSet<String>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT codex_options FROM book WHERE id = ?1",
            [book_id],
            |row| row.get(0),
        )
        .map_err(|_| AppError::NotFound(format!("书籍 {book_id}")))?;
    let value: Value =
        serde_json::from_str(&raw.unwrap_or_else(|| "{}".to_string())).unwrap_or_default();
    Ok(value
        .get("suppressedKeys")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default())
}

/// 去重键是否被作者屏蔽。
pub fn is_suppressed(conn: &Connection, book_id: &str, dedup_key: &str) -> AppResult<bool> {
    if dedup_key.is_empty() {
        return Ok(false);
    }
    Ok(read_suppressed_keys(conn, book_id)?.contains(dedup_key))
}

/// 记入屏蔽名单（codex_options.suppressedKeys），返回更新后的名单。
pub fn add_suppressed_key(conn: &Connection, book_id: &str, dedup_key: &str) -> AppResult<Vec<String>> {
    let mut keys = read_suppressed_keys(conn, book_id)?;
    keys.insert(dedup_key.to_string());
    let raw: Option<String> = conn
        .query_row(
            "SELECT codex_options FROM book WHERE id = ?1",
            [book_id],
            |row| row.get(0),
        )
        .map_err(|_| AppError::NotFound(format!("书籍 {book_id}")))?;
    let mut value: Value =
        serde_json::from_str(&raw.unwrap_or_else(|| "{}".to_string())).unwrap_or_default();
    let list: Vec<String> = keys.into_iter().collect();
    value["suppressedKeys"] = json!(list);
    conn.execute(
        "UPDATE book SET codex_options = ?2, updated_at = ?3 WHERE id = ?1",
        rusqlite::params![book_id, value.to_string(), now_iso()],
    )?;
    Ok(list)
}

// ---------- 锁定规则 ----------

/// 关闭类与修改类提案的锁定检查：目标记录 locked=1，或改动的字段在实体
/// locked_fields 里时拒绝；新增类不受限。
pub fn check_locked(conn: &Connection, book_id: &str, payload: &CodexProposalPayload) -> AppResult<()> {
    match payload {
        CodexProposalPayload::FactClose { entity_name, text, .. } => {
            let entity_id = match entity_name.trim() {
                "" => None,
                name => Some(
                    codex::find_entity_by_name(conn, book_id, name)?
                        .ok_or_else(|| AppError::Validation(format!("实体「{name}」不存在")))?
                        .id,
                ),
            };
            let rows = match &entity_id {
                Some(id) => codex::list_facts_by_entity(conn, id)?,
                None => codex::list_facts(conn, book_id)?,
            };
            for row in rows {
                if row.text == text.trim() && row.locked {
                    return Err(AppError::Validation(format!(
                        "事实「{}」已锁定，不能关闭或修改",
                        row.text
                    )));
                }
            }
            Ok(())
        }
        CodexProposalPayload::EntityEdit { name, new_name, category, aliases, summary, .. } => {
            let entity = codex::find_entity_by_name(conn, book_id, name)?
                .ok_or_else(|| AppError::Validation(format!("实体「{name}」不存在")))?;
            let locked: Vec<String> = serde_json::from_str(&entity.locked_fields).unwrap_or_default();
            let touched: Vec<&str> = [
                new_name.as_ref().map(|_| "name"),
                category.as_ref().map(|_| "category"),
                aliases.as_ref().map(|_| "aliases"),
                summary.as_ref().map(|_| "summary"),
            ]
            .into_iter()
            .flatten()
            .collect();
            for field in touched {
                if locked.iter().any(|item| item == field) {
                    return Err(AppError::Validation(format!(
                        "实体「{}」的字段 {field} 已锁定，不能修改",
                        entity.name
                    )));
                }
            }
            Ok(())
        }
        CodexProposalPayload::RelationEdit { from_name, to_name, relation, .. }
        | CodexProposalPayload::RelationDelete { from_name, to_name, relation } => {
            let from = codex::find_entity_by_name(conn, book_id, from_name)?
                .ok_or_else(|| AppError::Validation(format!("实体「{from_name}」不存在")))?;
            let to = codex::find_entity_by_name(conn, book_id, to_name)?
                .ok_or_else(|| AppError::Validation(format!("实体「{to_name}」不存在")))?;
            for row in codex::list_active_between(conn, book_id, &from.id, &to.id)? {
                if row.relation == relation.trim() && row.locked {
                    return Err(AppError::Validation(format!(
                        "关系「{}」已锁定，不能修改或删除",
                        row.relation
                    )));
                }
            }
            Ok(())
        }
        // 条目类与事件类没有锁定列；实体删除不受 locked_fields 限制。
        _ => Ok(()),
    }
}

/// 实体引用的解析结果：已入库（带 id）、只在待确认队列里、不存在。
enum EntityRef {
    Existing(String),
    Pending,
    Missing,
}

/// 待确认队列里能解析出来的全部提案载荷。
fn pending_payloads(
    conn: &Connection,
    book_id: &str,
) -> AppResult<impl Iterator<Item = CodexProposalPayload>> {
    Ok(codex::list_proposals(conn, book_id, true)?
        .into_iter()
        .filter_map(|record| serde_json::from_str(&record.payload).ok()))
}

/// 按名（含别名）解析实体：先查正式表，再查待确认的实体提案。
/// 新实体与它的条目/事实/关系常在同一轮提交，实体尚未确认时其附属提案允许入队。
fn resolve_entity_ref(conn: &Connection, book_id: &str, name: &str) -> AppResult<EntityRef> {
    if let Some(entity) = codex::find_entity_by_name(conn, book_id, name)? {
        return Ok(EntityRef::Existing(entity.id));
    }
    let target = name.trim().to_lowercase();
    for record in codex::list_proposals(conn, book_id, true)? {
        let Ok(CodexProposalPayload::Entity { name, aliases, .. }) =
            serde_json::from_str(&record.payload)
        else {
            continue;
        };
        let hit = name.trim().to_lowercase() == target
            || aliases
                .iter()
                .any(|alias| alias.trim().to_lowercase() == target);
        if hit {
            return Ok(EntityRef::Pending);
        }
    }
    Ok(EntityRef::Missing)
}

/// 按标题解析剧情线：已入库，或待确认的新剧情线提案。
fn thread_resolvable(conn: &Connection, book_id: &str, title: &str) -> AppResult<bool> {
    let target = title.trim();
    let existing = codex::list_threads(conn, book_id)?
        .iter()
        .any(|thread| thread.title.trim() == target);
    if existing {
        return Ok(true);
    }
    for record in codex::list_proposals(conn, book_id, true)? {
        let Ok(CodexProposalPayload::Thread { title, .. }) = serde_json::from_str(&record.payload)
        else {
            continue;
        };
        if title.trim() == target {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 章号必须对应已存在的章节（与物化同一口径），返回章节 id。
fn require_chapter(conn: &Connection, book_id: &str, chapter: i64, verb: &str) -> AppResult<String> {
    codex::chapter_id_at_order(conn, book_id, chapter)?
        .ok_or_else(|| AppError::Validation(format!("第 {chapter} 章不存在，无法{verb}")))
}

/// 目标存在性校验：所有提案引用的目标必须能定位到（与物化同一坐标）。
/// 指向不存在目标的提案在入库时拒绝，报错直接返回给模型，由它修正后重提；
/// 队列里只放确认时必然成功的提案，不让作者在「确认入库」时撞墙（ADR 0001 检验前置）。
pub fn check_targets_exist(
    conn: &Connection,
    book_id: &str,
    payload: &CodexProposalPayload,
) -> AppResult<()> {
    let hint = "：请先用 get_entity 查现状，确认目标后重试";
    let missing_entity = |name: &str, verb: &str| {
        AppError::Validation(format!(
            "实体「{name}」不存在，无法{verb}：新角色请先提交 type=entity 的提案，名称与别名用 get_entity 核对"
        ))
    };
    // 新增类附属提案（条目/事实/状态/事件/关系）引用的实体：已入库或待确认的实体提案均可。
    let require_entity = |name: &str, verb: &str| match resolve_entity_ref(conn, book_id, name)? {
        EntityRef::Missing => Err(missing_entity(name, verb)),
        _ => Ok(()),
    };
    match payload {
        CodexProposalPayload::Entry { entity_name, .. } => require_entity(entity_name, "新增条目"),
        CodexProposalPayload::Event { entity_name, .. } => require_entity(entity_name, "新增事件"),
        CodexProposalPayload::State { entity_name, .. } => require_entity(entity_name, "新增状态"),
        CodexProposalPayload::Fact { entity_name, .. } if !entity_name.trim().is_empty() => {
            require_entity(entity_name, "新增事实")
        }
        CodexProposalPayload::Relation { from_name, to_name, .. } => {
            let from = resolve_entity_ref(conn, book_id, from_name)?;
            let to = resolve_entity_ref(conn, book_id, to_name)?;
            if matches!(from, EntityRef::Missing) {
                return Err(missing_entity(from_name, "建立关系"));
            }
            if matches!(to, EntityRef::Missing) {
                return Err(missing_entity(to_name, "建立关系"));
            }
            let same = match (&from, &to) {
                (EntityRef::Existing(a), EntityRef::Existing(b)) => a == b,
                _ => from_name.trim().to_lowercase() == to_name.trim().to_lowercase(),
            };
            if same {
                return Err(AppError::Validation("关系的两端不能是同一实体".to_string()));
            }
            Ok(())
        }
        CodexProposalPayload::EntryClose { entity_name, title, .. } => {
            let entity = codex::find_entity_by_name(conn, book_id, entity_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{entity_name}」不存在，无法关闭条目{hint}"))
            })?;
            let open = !codex::list_open_entries_by_title(conn, book_id, &entity.id, title)?.is_empty();
            let name_key = entity_name.trim().to_lowercase();
            // 同一轮先提新条目再提过期的也放行：目标可以还在待确认的条目提案里。
            let pending = pending_payloads(conn, book_id)?.any(|payload| {
                matches!(
                    payload,
                    CodexProposalPayload::Entry { entity_name, title: pending_title, .. }
                        if entity_name.trim().to_lowercase() == name_key && pending_title.trim() == title.trim()
                )
            });
            if !open && !pending {
                return Err(AppError::Validation(format!(
                    "实体「{entity_name}」没有未过期的「{title}」条目可关闭{hint}"
                )));
            }
            Ok(())
        }
        CodexProposalPayload::FactClose { entity_name, text, to_chapter, .. } => {
            let to_chapter_id = require_chapter(conn, book_id, *to_chapter, "关闭事实")?;
            let order = codex::chapter_order(conn, &to_chapter_id)?;
            let entity_id = match entity_name.trim() {
                "" => None,
                name => Some(
                    codex::find_entity_by_name(conn, book_id, name)?
                        .ok_or_else(|| {
                            AppError::Validation(format!("实体「{name}」不存在，无法关闭事实{hint}"))
                        })?
                        .id,
                ),
            };
            let rows = match &entity_id {
                Some(id) => codex::list_facts_by_entity(conn, id)?,
                None => codex::list_facts(conn, book_id)?,
            };
            for old in rows {
                if old.text != text.trim() {
                    continue;
                }
                if codex::is_valid_at(
                    conn,
                    old.from_chapter_id.as_deref(),
                    old.to_chapter_id.as_deref(),
                    order,
                )? {
                    return Ok(());
                }
            }
            // 目标事实可以还在待确认的事实提案里（同一轮先提事实再提过期）。
            let text_key = text.trim().to_lowercase();
            let entity_key = entity_name.trim().to_lowercase();
            if pending_payloads(conn, book_id)?.any(|payload| {
                matches!(
                    payload,
                    CodexProposalPayload::Fact { entity_name, text, .. }
                        if text.trim().to_lowercase() == text_key
                            && (entity_key.is_empty() || entity_name.trim().to_lowercase() == entity_key)
                )
            }) {
                return Ok(());
            }
            Err(AppError::Validation(format!(
                "没有仍生效的「{text}」事实可关闭{hint}"
            )))
        }
        CodexProposalPayload::ThreadBeat { title, chapter, .. } => {
            if !thread_resolvable(conn, book_id, title)? {
                return Err(AppError::Validation(format!(
                    "剧情线「{title}」不存在，无法记录推进：请先用 list_threads 查询现有剧情线并按原标题提交，确实是新剧情线则改用 type=thread 新建"
                )));
            }
            require_chapter(conn, book_id, *chapter, "记录推进")?;
            Ok(())
        }
        CodexProposalPayload::Summary { chapter, .. } => {
            require_chapter(conn, book_id, *chapter, "写入章摘要").map(|_| ())
        }

        CodexProposalPayload::EntityDelete { name } => {
            if codex::find_entity_by_name(conn, book_id, name)?.is_none() {
                return Err(AppError::Validation(format!(
                    "实体「{name}」不存在，无法删除{hint}"
                )));
            }
            Ok(())
        }
        CodexProposalPayload::EntryEdit { entity_name, title, .. }
        | CodexProposalPayload::EntryDelete { entity_name, title } => {
            let verb = if matches!(payload, CodexProposalPayload::EntryEdit { .. }) {
                "编辑"
            } else {
                "删除"
            };
            let entity = codex::find_entity_by_name(conn, book_id, entity_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{entity_name}」不存在，无法{verb}条目{hint}"))
            })?;
            if codex::list_open_entries_by_title(conn, book_id, &entity.id, title)?.is_empty() {
                return Err(AppError::Validation(format!(
                    "实体「{entity_name}」没有未过期的「{title}」条目可{verb}{hint}"
                )));
            }
            Ok(())
        }
        CodexProposalPayload::EventEdit { entity_name, title, .. }
        | CodexProposalPayload::EventDelete { entity_name, title } => {
            let verb = if matches!(payload, CodexProposalPayload::EventEdit { .. }) {
                "编辑"
            } else {
                "删除"
            };
            let entity = codex::find_entity_by_name(conn, book_id, entity_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{entity_name}」不存在，无法{verb}事件{hint}"))
            })?;
            let hit = codex::list_events_by_entity(conn, &entity.id)?
                .iter()
                .any(|row| row.title == title.trim());
            if !hit {
                return Err(AppError::Validation(format!(
                    "实体「{entity_name}」没有「{title}」事件可{verb}{hint}"
                )));
            }
            Ok(())
        }
        CodexProposalPayload::RelationEdit { from_name, to_name, relation, .. }
        | CodexProposalPayload::RelationDelete { from_name, to_name, relation } => {
            let verb = if matches!(payload, CodexProposalPayload::RelationEdit { .. }) {
                "编辑"
            } else {
                "删除"
            };
            let from = codex::find_entity_by_name(conn, book_id, from_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{from_name}」不存在，无法{verb}关系{hint}"))
            })?;
            let to = codex::find_entity_by_name(conn, book_id, to_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{to_name}」不存在，无法{verb}关系{hint}"))
            })?;
            let hit = codex::list_active_between(conn, book_id, &from.id, &to.id)?
                .iter()
                .any(|row| row.relation == relation.trim());
            if !hit {
                return Err(AppError::Validation(format!(
                    "「{from_name}」与「{to_name}」之间没有「{relation}」的有效关系可{verb}{hint}"
                )));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

// ---------- 自动入账（带反向操作） ----------

type ReverseOps = Vec<Value>;

fn reverse_of_insert(kind: &str, new_id: &str) -> Value {
    json!({ "op": format!("delete_{kind}"), "id": new_id })
}

/// 入账一条事实：slot 非空时先记下将被同类替换关闭的旧记录。
/// `chapter_id` 为 None（草稿提取）时起点与来源章节记空。
fn post_fact(
    conn: &Connection,
    book_id: &str,
    chapter_id: Option<&str>,
    payload: &CodexProposalPayload,
    now: &str,
) -> AppResult<(String, ReverseOps)> {
    let CodexProposalPayload::Fact { entity_name, text, facet, slot, evidence, .. } = payload else {
        return Err(AppError::Internal("post_fact 收到非事实提案".to_string()));
    };
    let entity = match entity_name.trim() {
        "" => None,
        name => Some(
            codex::find_entity_by_name(conn, book_id, name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{name}」不存在，请先确认对应实体提案"))
            })?,
        ),
    };
    let entity_id = entity.as_ref().map(|entity| entity.id.clone());
    let entity_label = entity
        .as_ref()
        .map(|entity| entity.name.clone())
        .unwrap_or_else(|| "全书".to_string());

    // 同类替换前先记旧值（撤销时恢复；insert_fact 会关闭全部有效的同 slot 记录）。
    let mut reverse: ReverseOps = Vec::new();
    if let Some(slot) = slot {
        let rows = match &entity_id {
            Some(id) => codex::list_facts_by_entity(conn, id)?,
            None => codex::list_facts(conn, book_id)?,
        };
        for old in rows {
            if old.slot.as_deref() != Some(slot.as_str()) {
                continue;
            }
            reverse.push(json!({
                "op": "restore_fact",
                "id": old.id,
                "toCh": old.to_chapter_id,
            }));
        }
    }

    let fact_id = uuid::Uuid::new_v4().to_string();
    codex::insert_fact(
        conn,
        &codex::FactRecord {
            id: fact_id.clone(),
            book_id: book_id.to_string(),
            entity_id: entity_id.clone(),
            text: text.trim().to_string(),
            facet: facet.clone(),
            slot: slot.clone(),
            limits: None,
            from_chapter_id: chapter_id.map(str::to_string),
            to_chapter_id: None,
            source_chapter_id: chapter_id.map(str::to_string),
            evidence: evidence.trim().to_string(),
            origin: "ai".to_string(),
            locked: false,
            is_pinned: false,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        },
    )?;
    // 旧记录恢复排最前（撤销时先恢复关闭、再删新插入，顺序其实无关，保持可读）。
    reverse.push(reverse_of_insert("fact", &fact_id));
    Ok((format!("{entity_label}：事实「{}」", text.trim()), reverse))
}

/// 入账一条状态推进：同 key 旧记录的关闭属于推进的一部分，不单独确认。
fn post_state(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
    payload: &CodexProposalPayload,
    now: &str,
) -> AppResult<(String, ReverseOps)> {
    let CodexProposalPayload::State { entity_name, key, value, evidence, .. } = payload else {
        return Err(AppError::Internal("post_state 收到非状态提案".to_string()));
    };
    let entity = codex::find_entity_by_name(conn, book_id, entity_name)?.ok_or_else(|| {
        AppError::Validation(format!("实体「{entity_name}」不存在，请先确认对应实体提案"))
    })?;

    // 关闭前先记旧值。
    let mut reverse: ReverseOps = Vec::new();
    for old in codex::list_states_by_entity(conn, &entity.id)? {
        if old.key != *key {
            continue;
        }
        let current_order = range::chapter_order(conn, chapter_id)?;
        let valid = range::is_valid_at(
            conn,
            old.from_chapter_id.as_deref(),
            old.to_chapter_id.as_deref(),
            current_order,
        )?;
        if valid {
            reverse.push(json!({
                "op": "restore_state",
                "id": old.id,
                "toCh": old.to_chapter_id,
            }));
        }
    }

    let state_id = uuid::Uuid::new_v4().to_string();
    codex::insert_state(
        conn,
        &codex::StateRecord {
            id: state_id.clone(),
            book_id: book_id.to_string(),
            entity_id: entity.id.clone(),
            key: key.clone(),
            value: value.trim().to_string(),
            from_chapter_id: Some(chapter_id.to_string()),
            to_chapter_id: None,
            evidence: evidence.trim().to_string(),
            origin: "ai".to_string(),
            locked: false,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        },
    )?;
    reverse.push(reverse_of_insert("state", &state_id));
    Ok((
        format!("{}：状态 {}={}", entity.name, key, value.trim()),
        reverse,
    ))
}

/// 入账一条剧情线推进：追加一拍、更新状态与最近推进章。
fn post_thread_beat(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
    payload: &CodexProposalPayload,
    now: &str,
) -> AppResult<(String, ReverseOps)> {
    let CodexProposalPayload::ThreadBeat { title, note, .. } = payload else {
        return Err(AppError::Internal("post_thread_beat 收到非推进提案".to_string()));
    };
    let thread = codex::list_threads(conn, book_id)?
        .into_iter()
        .find(|thread| thread.title.trim() == title.trim())
        .ok_or_else(|| AppError::Validation(format!("剧情线「{title}」不存在，请先创建")))?;
    let previous = json!({
        "op": "restore_thread",
        "id": thread.id,
        "beats": thread.beats,
        "status": thread.status,
        "lastBeatCh": thread.last_beat_chapter_id,
    });
    let mut beats: Vec<Value> = serde_json::from_str(&thread.beats).unwrap_or_default();
    beats.push(json!({ "chapterId": chapter_id, "note": note.trim() }));
    let mut record = thread.clone();
    record.beats = serde_json::to_string(&beats).unwrap_or_else(|_| "[]".to_string());
    record.last_beat_chapter_id = Some(chapter_id.to_string());
    if record.status == "open" {
        record.status = "advancing".to_string();
    }
    record.updated_at = now.to_string();
    codex::update_thread(conn, &record)?;
    Ok((
        format!("剧情线「{}」推进：{}", thread.title, note.trim()),
        vec![previous],
    ))
}

/// 入账章摘要：覆盖该章摘要（撤销时还原旧摘要，原来没有就删行）。
fn post_summary(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
    payload: &CodexProposalPayload,
    now: &str,
) -> AppResult<(String, ReverseOps)> {
    let CodexProposalPayload::Summary { summary, ending_mood, threads_touched, .. } = payload else {
        return Err(AppError::Internal("post_summary 收到非摘要提案".to_string()));
    };
    let previous = codex::find_chapter_summary(conn, chapter_id)?;
    let reverse = vec![json!({
        "op": "restore_summary",
        "chapterId": chapter_id,
        "previous": previous.map(|row| json!({
            "summary": row.summary,
            "endingMood": row.ending_mood,
            "threadsTouched": row.threads_touched,
        })),
    })];
    // threads_touched 是剧情线标题列表：解析成 id，匹配不上的丢弃。
    let all_threads = codex::list_threads(conn, book_id)?;
    let thread_ids: Vec<String> = threads_touched
        .iter()
        .filter_map(|title| {
            all_threads
                .iter()
                .find(|thread| thread.title.trim() == title.trim())
                .map(|thread| thread.id.clone())
        })
        .collect();
    codex::upsert_chapter_summary(
        conn,
        &codex::ChapterSummaryRecord {
            chapter_id: chapter_id.to_string(),
            book_id: book_id.to_string(),
            summary: summary.trim().to_string(),
            ending_mood: ending_mood.trim().to_string(),
            threads_touched: serde_json::to_string(&thread_ids)
                .unwrap_or_else(|_| "[]".to_string()),
            updated_at: now.to_string(),
        },
    )?;
    Ok((format!("第 {} 章摘要已入账", range::chapter_order(conn, chapter_id)?), reverse))
}

/// 入账时间线：覆盖该章时间线（撤销时还原旧行，原来没有就删行）。
fn post_timeline(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
    payload: &CodexProposalPayload,
    now: &str,
) -> AppResult<(String, ReverseOps)> {
    let CodexProposalPayload::Timeline { story_time, events, outcome, .. } = payload else {
        return Err(AppError::Internal("post_timeline 收到非时间线提案".to_string()));
    };
    let chapter_no = range::chapter_order(conn, chapter_id)?;
    let previous = codex::find_timeline(conn, chapter_id)?;
    let reverse = vec![json!({
        "op": "restore_timeline",
        "chapterId": chapter_id,
        "chapterNo": chapter_no,
        "previous": previous.map(|row| json!({
            "storyTime": row.story_time,
            "events": row.events,
            "outcome": row.outcome,
        })),
    })];
    codex::upsert_timeline(
        conn,
        &codex::TimelineRecord {
            id: uuid::Uuid::new_v4().to_string(),
            chapter_id: Some(chapter_id.to_string()),
            book_id: book_id.to_string(),
            chapter_no,
            story_time: story_time.trim().to_string(),
            events: serde_json::to_string(events).unwrap_or_else(|_| "[]".to_string()),
            outcome: outcome.trim().to_string(),
            updated_at: now.to_string(),
        },
    )?;
    Ok((
        format!("第 {} 章时间线已入账", range::chapter_order(conn, chapter_id)?),
        reverse,
    ))
}

/// 执行反向操作（撤销一条入账）。
pub fn apply_reverse(conn: &Connection, reverse: &str, now: &str) -> AppResult<()> {
    let ops: Vec<Value> = serde_json::from_str(reverse).unwrap_or_default();
    for op in ops {
        let kind = op.get("op").and_then(Value::as_str).unwrap_or_default();
        match kind {
            "delete_fact" => {
                let id = op.get("id").and_then(Value::as_str).unwrap_or_default();
                codex::delete_fact(conn, id)?;
            }
            "restore_fact" => {
                let id = op.get("id").and_then(Value::as_str).unwrap_or_default();
                let to_ch: Option<String> = op.get("toCh").and_then(Value::as_str).map(str::to_string);
                if let Some(mut record) = codex::find_fact(conn, id)? {
                    record.to_chapter_id = to_ch;
                    record.updated_at = now.to_string();
                    codex::update_fact(conn, &record)?;
                }
            }
            "delete_state" => {
                let id = op.get("id").and_then(Value::as_str).unwrap_or_default();
                codex::delete_state(conn, id)?;
            }
            "restore_state" => {
                let id = op.get("id").and_then(Value::as_str).unwrap_or_default();
                let to_ch: Option<String> = op.get("toCh").and_then(Value::as_str).map(str::to_string);
                if let Some(mut record) = codex::find_state(conn, id)? {
                    record.to_chapter_id = to_ch;
                    record.updated_at = now.to_string();
                    codex::update_state(conn, &record)?;
                }
            }
            "restore_thread" => {
                let id = op.get("id").and_then(Value::as_str).unwrap_or_default();
                if let Some(mut record) = codex::find_thread(conn, id)? {
                    record.beats = op
                        .get("beats")
                        .and_then(Value::as_str)
                        .unwrap_or("[]")
                        .to_string();
                    record.status = op
                        .get("status")
                        .and_then(Value::as_str)
                        .unwrap_or(&record.status)
                        .to_string();
                    record.last_beat_chapter_id = op
                        .get("lastBeatCh")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    record.updated_at = now.to_string();
                    codex::update_thread(conn, &record)?;
                }
            }
            "restore_summary" => {
                let chapter_id = op.get("chapterId").and_then(Value::as_str).unwrap_or_default();
                match op.get("previous") {
                    Some(Value::Null) | None => {
                        codex::delete_chapter_summary(conn, chapter_id)?;
                    }
                    Some(previous) => {
                        codex::upsert_chapter_summary(
                            conn,
                            &codex::ChapterSummaryRecord {
                                chapter_id: chapter_id.to_string(),
                                book_id: String::new(), // upsert 不改 book_id 之外列？保持原值安全：先查旧行
                                summary: previous.get("summary").and_then(Value::as_str).unwrap_or_default().to_string(),
                                ending_mood: previous.get("endingMood").and_then(Value::as_str).unwrap_or_default().to_string(),
                                threads_touched: previous
                                    .get("threadsTouched")
                                    .and_then(Value::as_str)
                                    .unwrap_or("[]")
                                    .to_string(),
                                updated_at: now.to_string(),
                            },
                        )?;
                    }
                }
            }
            "restore_timeline" => {
                let chapter_id = op.get("chapterId").and_then(Value::as_str).unwrap_or_default();
                let chapter_no = op.get("chapterNo").and_then(Value::as_i64).unwrap_or_default();
                let book_id = crate::store::chapter::find(conn, chapter_id)?
                    .map(|chapter| chapter.book_id)
                    .ok_or_else(|| AppError::Validation(format!("章节 {chapter_id} 不存在，无法撤销时间线")))?;
                match op.get("previous") {
                    Some(Value::Null) | None => {
                        codex::delete_timeline(conn, chapter_id)?;
                    }
                    Some(previous) => {
                        codex::upsert_timeline(
                            conn,
                            &codex::TimelineRecord {
                                id: uuid::Uuid::new_v4().to_string(),
                                chapter_id: Some(chapter_id.to_string()),
                                book_id,
                                chapter_no,
                                story_time: previous.get("storyTime").and_then(Value::as_str).unwrap_or_default().to_string(),
                                events: previous.get("events").and_then(Value::as_str).unwrap_or("[]").to_string(),
                                outcome: previous.get("outcome").and_then(Value::as_str).unwrap_or_default().to_string(),
                                updated_at: now.to_string(),
                            },
                        )?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

// ---------- 抽取批次处理 ----------

/// 与已入账流水去重：同一去重键的记录已存在（posted/kept）时视为重复。
fn ledger_has_key(conn: &Connection, book_id: &str, dedup_key: &str) -> AppResult<bool> {
    if dedup_key.is_empty() {
        return Ok(false);
    }
    for record in ledger::list_posted(conn, book_id)? {
        let Ok(payload) = serde_json::from_str::<CodexProposalPayload>(&record.payload) else {
            continue;
        };
        if proposal_dedup_key(conn, book_id, &payload)? == dedup_key {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 一批抽取提案的入库结果。
pub struct BatchOutcome {
    pub pending: Vec<CodexProposalDto>,
    pub posted: usize,
    pub dropped: usize,
}

/// 处理一批抽取提案：原句核对 → 屏蔽 → 去重 → 自动入账 / 待确认。
/// 单条失败只丢弃该条，不毁掉整批。
/// 自动入账一批提取提案。`source_chapter_id` 为 None（草稿提取）时：
/// 事实照常入账但起点与来源章节记空，其余章节锚定的类型一律降级为待确认提案。
/// `content` 是提取来源文本（章节正文或草稿正文），原句核对以它为准。
pub fn process_extract_batch(
    conn: &Connection,
    book_id: &str,
    source_chapter_id: Option<&str>,
    content: &str,
    items: Vec<(CodexProposalPayload, String)>,
) -> AppResult<BatchOutcome> {
    let now = now_iso();
    let mut outcome = BatchOutcome { pending: Vec::new(), posted: 0, dropped: 0 };

    for (payload, evidence) in items {
        // 1. 原句核对。
        if !verify_evidence(&evidence, content) {
            outcome.dropped += 1;
            continue;
        }
        // 2. 检验前置（枚举归一等），不合格丢弃。
        let payload = match normalize_and_validate(&payload) {
            Ok(payload) => payload,
            Err(_) => {
                outcome.dropped += 1;
                continue;
            }
        };
        // 3. 屏蔽与去重。
        let dedup_key = proposal_dedup_key(conn, book_id, &payload)?;
        if is_suppressed(conn, book_id, &dedup_key)? {
            outcome.dropped += 1;
            continue;
        }
        if pending_has_dup(conn, book_id, &payload)? || ledger_has_key(conn, book_id, &dedup_key)? {
            outcome.dropped += 1;
            continue;
        }
        // 4. 分类处理。无来源章节时只有事实能直接入账。
        let posted = match (&payload, source_chapter_id) {
            (CodexProposalPayload::Fact { .. }, chapter) => {
                Some(post_fact(conn, book_id, chapter, &payload, &now))
            }
            (CodexProposalPayload::State { .. }, Some(chapter)) => {
                Some(post_state(conn, book_id, chapter, &payload, &now))
            }
            (CodexProposalPayload::ThreadBeat { .. }, Some(chapter)) => {
                Some(post_thread_beat(conn, book_id, chapter, &payload, &now))
            }
            (CodexProposalPayload::Summary { .. }, Some(chapter)) => {
                Some(post_summary(conn, book_id, chapter, &payload, &now))
            }
            (CodexProposalPayload::Timeline { .. }, Some(chapter)) => {
                Some(post_timeline(conn, book_id, chapter, &payload, &now))
            }
            _ => None,
        };
        match posted {
            Some(Ok((summary, reverse))) => {
                ledger::insert_ledger(
                    conn,
                    &LedgerRecord {
                        id: uuid::Uuid::new_v4().to_string(),
                        book_id: book_id.to_string(),
                        chapter_id: source_chapter_id.map(str::to_string),
                        proposal_id: None,
                        kind: ledger_kind(&payload).to_string(),
                        summary,
                        payload: serde_json::to_string(&payload).unwrap_or_default(),
                        reverse: serde_json::to_string(&reverse).unwrap_or_default(),
                        status: "posted".to_string(),
                        created_at: now.clone(),
                        updated_at: now.clone(),
                    },
                )?;
                outcome.posted += 1;
            }
            // 实体/剧情线解析失败、锁定拒绝等校验错误：降级为待确认提案或丢弃。
            Some(Err(AppError::Validation(_))) | None => {
                match insert_proposal_record(conn, book_id, &payload, &evidence, "extract") {
                    Ok(InsertOutcome::Inserted(record)) => {
                        outcome.pending.push(to_proposal_dto(record)?);
                    }
                    Ok(InsertOutcome::Duplicate(_)) | Ok(InsertOutcome::Suppressed) => {
                        outcome.dropped += 1;
                    }
                    // 锁定拒绝等校验错误：只丢弃该条，不毁掉整批。
                    Err(AppError::Validation(_)) => {
                        outcome.dropped += 1;
                    }
                    Err(error) => return Err(error),
                }
            }
            Some(Err(error)) => return Err(error),
        }
    }
    Ok(outcome)
}

fn ledger_kind(payload: &CodexProposalPayload) -> &'static str {
    match payload {
        CodexProposalPayload::Fact { .. } => "fact",
        CodexProposalPayload::State { .. } => "state",
        CodexProposalPayload::ThreadBeat { .. } => "thread_beat",
        CodexProposalPayload::Summary { .. } => "summary",
        CodexProposalPayload::Timeline { .. } => "timeline",
        _ => "other",
    }
}

/// 待确认队列按名字归一键去重（与 insert_proposal_record 同一道闸，提前判重）。
fn pending_has_dup(
    conn: &Connection,
    book_id: &str,
    payload: &CodexProposalPayload,
) -> AppResult<bool> {
    let new_key = proposal_dup_key(&payload);
    for existing in codex::list_proposals(conn, book_id, true)? {
        let Ok(existing_payload) = serde_json::from_str::<CodexProposalPayload>(&existing.payload)
        else {
            continue;
        };
        if proposal_dup_key(&existing_payload) == new_key {
            return Ok(true);
        }
    }
    Ok(false)
}

// ---------- 收件箱命令 ----------

use crate::commands::AppContext;

impl AppContext {
    /// 收件箱：本章自动入了哪些账，按章分组，超 10 章未处理标记待查。
    pub fn codex_inbox(&self, book_id: &str) -> AppResult<Vec<CodexInboxGroupDto>> {
        self.store.with_conn(|conn| inbox_groups(conn, book_id))
    }

    /// 按条撤销一条自动入账。
    pub fn undo_codex_ledger(&self, entry_id: &str) -> AppResult<()> {
        self.store.with_conn(|conn| undo_ledger_entry(conn, entry_id))
    }

    /// 整章撤销。
    pub fn undo_codex_chapter(&self, book_id: &str, chapter_id: &str) -> AppResult<usize> {
        self.store
            .with_conn(|conn| undo_chapter(conn, book_id, chapter_id))
    }

    /// 整章保留（不再提示，也不撤销）。
    pub fn keep_codex_chapter(&self, book_id: &str, chapter_id: &str) -> AppResult<usize> {
        self.store
            .with_conn(|conn| keep_chapter(conn, book_id, chapter_id))
    }

    /// 「以后不要再提」：把提案的去重键记入 book.codex_options.suppressedKeys，
    /// 之后同一键的提案直接丢弃；同时把该提案标记为丢弃。
    pub fn suppress_codex_proposal(&self, book_id: &str, proposal_id: &str) -> AppResult<()> {
        self.store.with_conn(|conn| {
            let record = codex::find_proposal(conn, proposal_id)?
                .ok_or_else(|| AppError::NotFound(format!("提案 {proposal_id}")))?;
            if record.book_id != book_id {
                return Err(AppError::Validation("提案不属于这本书".to_string()));
            }
            let key = match &record.dedup_key {
                Some(key) => key.clone(),
                None => {
                    let payload: CodexProposalPayload = serde_json::from_str(&record.payload)
                        .map_err(|error| {
                            AppError::Internal(format!("提案载荷解析失败：{error}"))
                        })?;
                    proposal_dedup_key(conn, book_id, &payload)?
                }
            };
            if !key.is_empty() {
                add_suppressed_key(conn, book_id, &key)?;
            }
            codex::set_proposal_status(conn, proposal_id, "discarded", &now_iso())
        })
    }
}

/// 收件箱：入账记录按章分组；超过 10 章未处理的章标记 stale（待查）。
pub fn inbox_groups(conn: &Connection, book_id: &str) -> AppResult<Vec<CodexInboxGroupDto>> {
    let records = ledger::list_posted(conn, book_id)?;
    let latest: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(order_index), -1) + 1 FROM chapter WHERE book_id = ?1",
            [book_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let mut order: Vec<String> = Vec::new();
    let mut groups: std::collections::HashMap<String, Vec<LedgerRecord>> = std::collections::HashMap::new();
    for record in records {
        let key = record.chapter_id.clone().unwrap_or_default();
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(record);
    }
    let mut result = Vec::new();
    for key in order {
        let entries = &groups[&key];
        let (chapter_no, stale) = if key.is_empty() {
            (0, false)
        } else {
            let no = range::chapter_order(conn, &key)?;
            (no, latest - no > STALE_CHAPTERS)
        };
        result.push(CodexInboxGroupDto {
            chapter_id: key.clone(),
            chapter_no,
            stale,
            entries: entries
                .iter()
                .map(|record| CodexLedgerEntryDto {
                    id: record.id.clone(),
                    chapter_id: record.chapter_id.clone(),
                    kind: record.kind.clone(),
                    summary: record.summary.clone(),
                    // 原句存在入账载荷的 evidence 字段里，取出给收件箱展示。
                    evidence: serde_json::from_str::<serde_json::Value>(&record.payload)
                        .ok()
                        .and_then(|payload| {
                            payload
                                .get("evidence")
                                .and_then(|value| value.as_str().map(str::to_string))
                        })
                        .unwrap_or_default(),
                    status: record.status.clone(),
                    created_at: record.created_at.clone(),
                })
                .collect(),
        });
    }
    Ok(result)
}

/// 撤销一条入账：执行反向操作并标记 undone。
pub fn undo_ledger_entry(conn: &Connection, entry_id: &str) -> AppResult<()> {
    let record = ledger::find_ledger(conn, entry_id)?
        .ok_or_else(|| AppError::NotFound(format!("入账记录 {entry_id}")))?;
    if record.status == "undone" {
        return Err(AppError::Validation("该记录已撤销".to_string()));
    }
    apply_reverse(conn, &record.reverse, &now_iso())?;
    ledger::set_ledger_status(conn, entry_id, "undone", &now_iso())
}

/// 整章撤销 / 整章保留。
pub fn undo_chapter(conn: &Connection, book_id: &str, chapter_id: &str) -> AppResult<usize> {
    let now = now_iso();
    let mut count = 0;
    for record in ledger::list_posted_by_chapter(conn, book_id, chapter_id)? {
        apply_reverse(conn, &record.reverse, &now)?;
        ledger::set_ledger_status(conn, &record.id, "undone", &now)?;
        count += 1;
    }
    Ok(count)
}

pub fn keep_chapter(conn: &Connection, book_id: &str, chapter_id: &str) -> AppResult<usize> {
    let now = now_iso();
    let mut count = 0;
    for record in ledger::list_posted_by_chapter(conn, book_id, chapter_id)? {
        ledger::set_ledger_status(conn, &record.id, "kept", &now)?;
        count += 1;
    }
    Ok(count)
}

// ---------- 作战图写前检查 ----------

/// 模型产出的作战图：名字匹配到库里的 id 后 upsert，并做写前检查。
/// 名字匹配不上的条目丢弃并写入 conflicts。
pub fn build_chapter_plan_from_output(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
    intent: &str,
    output: &str,
) -> AppResult<crate::shared::dto::CodexChapterPlanDto> {
    // 宽容解析：截取首尾大括号内的 JSON 对象。
    let trimmed = output.trim();
    let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) else {
        return Err(AppError::Validation("作战图输出不是 JSON 对象".to_string()));
    };
    let value: Value = serde_json::from_str(&trimmed[start..=end])
        .map_err(|error| AppError::Validation(format!("作战图输出解析失败：{error}")))?;

    let goal = value.get("goal").and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let ending_mood = value
        .get("endingMood")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();

    // cast / location / threads：名字匹配实体与剧情线，匹配不上的丢弃并记 conflicts。
    let mut cast_ids = Vec::new();
    let mut unmatched_entities = Vec::new();
    for name in value.get("cast").and_then(Value::as_array).into_iter().flatten() {
        let Some(name) = name.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        match codex::find_entity_by_name(conn, book_id, name)? {
            Some(entity) => {
                if !cast_ids.contains(&entity.id) {
                    cast_ids.push(entity.id);
                }
            }
            None => unmatched_entities.push(name.to_string()),
        }
    }
    let location_id = match value.get("location").and_then(Value::as_str).map(str::trim) {
        Some("") | None => None,
        Some(name) => match codex::find_entity_by_name(conn, book_id, name)? {
            Some(entity) => Some(entity.id),
            None => {
                unmatched_entities.push(name.to_string());
                None
            }
        },
    };
    let mut thread_ids = Vec::new();
    let mut unmatched_threads = Vec::new();
    for title in value.get("threads").and_then(Value::as_array).into_iter().flatten() {
        let Some(title) = title.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        match codex::list_threads(conn, book_id)?
            .into_iter()
            .find(|thread| thread.title.trim().to_lowercase() == title.to_lowercase())
        {
            Some(thread) => {
                if !thread_ids.contains(&thread.id) {
                    thread_ids.push(thread.id);
                }
            }
            None => unmatched_threads.push(title.to_string()),
        }
    }

    // 节拍（beats）：cast 是实体名，按章级 cast 同样的匹配逻辑换成 id；
    // 匹配不上的名字原样保留，由 validate_beats 剔除并记冲突说明。
    // 模型没输出 beats 或输出不是数组时存空数组，不报错。
    let mut beats: Vec<codex::Beat> = Vec::new();
    for beat_value in value.get("beats").and_then(Value::as_array).into_iter().flatten() {
        let mut cast = Vec::new();
        for name in beat_value.get("cast").and_then(Value::as_array).into_iter().flatten() {
            let Some(name) = name.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let id = match codex::find_entity_by_name(conn, book_id, name)? {
                Some(entity) => entity.id,
                None => name.to_string(),
            };
            if !cast.contains(&id) {
                cast.push(id);
            }
        }
        beats.push(codex::Beat {
            cast,
            goal: beat_value.get("goal").and_then(Value::as_str).unwrap_or_default().trim().to_string(),
            obstacle: beat_value.get("obstacle").and_then(Value::as_str).unwrap_or_default().trim().to_string(),
            entry_state: beat_value.get("entryState").and_then(Value::as_str).unwrap_or_default().trim().to_string(),
            exit_state: beat_value.get("exitState").and_then(Value::as_str).unwrap_or_default().trim().to_string(),
        });
    }
    // 禁令（constraints）：归一校验，不合格报校验错误。
    let constraints: Vec<String> = value
        .get("constraints")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_string))
        .collect();
    let constraints = codex::validate_constraints(&constraints)?;

    let mut conflicts = plan_conflicts(
        conn,
        book_id,
        chapter_id,
        &cast_ids,
        &thread_ids,
        &unmatched_entities,
        &unmatched_threads,
    )?;
    // 节拍校验：剔除无效实体 id，冲突说明并入 conflicts。
    let (beats, beat_conflicts) = codex::validate_beats(conn, book_id, &beats)?;
    for message in beat_conflicts {
        conflicts.push(json!({
            "type": "beat_cast_removed",
            "message": message,
        }));
    }

    let record = codex::ChapterPlanRecord {
        chapter_id: chapter_id.to_string(),
        book_id: book_id.to_string(),
        intent: intent.to_string(),
        goal,
        cast: serde_json::to_string(&cast_ids).unwrap_or_else(|_| "[]".to_string()),
        location_id,
        threads: serde_json::to_string(&thread_ids).unwrap_or_else(|_| "[]".to_string()),
        ending_mood,
        conflicts: serde_json::to_string(&conflicts).unwrap_or_else(|_| "[]".to_string()),
        beats: serde_json::to_string(&beats).unwrap_or_else(|_| "[]".to_string()),
        constraints: serde_json::to_string(&constraints).unwrap_or_else(|_| "[]".to_string()),
        updated_at: now_iso(),
    };
    codex::upsert_chapter_plan(conn, &record)?;
    Ok(crate::shared::dto::CodexChapterPlanDto {
        chapter_id: record.chapter_id,
        book_id: record.book_id,
        intent: record.intent,
        goal: record.goal,
        cast: serde_json::from_str(&record.cast).unwrap_or_default(),
        location_id: record.location_id,
        threads: serde_json::from_str(&record.threads).unwrap_or_default(),
        ending_mood: record.ending_mood,
        conflicts: record.conflicts,
        beats: serde_json::from_str(&record.beats).unwrap_or_default(),
        constraints: serde_json::from_str(&record.constraints).unwrap_or_default(),
        updated_at: record.updated_at,
    })
}

/// 覆盖某章的卷计划范围（章号），没有覆盖的卷计划时返回 None。
pub struct VolumeCover {
    pub from_order: Option<i64>,
    pub to_order: Option<i64>,
}

pub fn volume_covering(
    conn: &Connection,
    book_id: &str,
    order: i64,
) -> AppResult<Option<VolumeCover>> {
    let covering = codex::list_volume_plans(conn, book_id)?
        .into_iter()
        .find(|volume| {
            let from_ok = match &volume.from_chapter_id {
                None => true,
                Some(id) => range::chapter_order(conn, id).map(|from| from <= order).unwrap_or(false),
            };
            let to_ok = match &volume.to_chapter_id {
                None => true,
                Some(id) => range::chapter_order(conn, id).map(|to| to >= order).unwrap_or(false),
            };
            from_ok && to_ok
        });
    Ok(covering.map(|volume| {
        let from_order = volume
            .from_chapter_id
            .as_deref()
            .map(|id| range::chapter_order(conn, id))
            .transpose()
            .ok()
            .flatten();
        let to_order = volume
            .to_chapter_id
            .as_deref()
            .map(|id| range::chapter_order(conn, id))
            .transpose()
            .ok()
            .flatten();
        VolumeCover {
            from_order,
            to_order,
        }
    }))
}

/// 写前检查（确定性执行，不交给模型）：只提示、不阻断。
/// 不检查「地点与上一章所在地冲突」——误报率高，作者会学会无视整个列表。
pub fn plan_conflicts(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
    cast_ids: &[String],
    thread_ids: &[String],
    unmatched_entities: &[String],
    unmatched_threads: &[String],
) -> AppResult<Vec<Value>> {
    let mut conflicts: Vec<Value> = Vec::new();
    let entities = codex::list_entities(conn, book_id)?;
    for entity_id in cast_ids {
        let Some(entity) = entities.iter().find(|entity| &entity.id == entity_id) else {
            continue;
        };
        // 点名的实体在该章没有任何有效状态（已离场/死亡/毁灭）。
        if entity.status != "active" {
            conflicts.push(json!({
                "type": "entity_inactive",
                "name": entity.name,
                "message": format!("实体「{}」当前状态为 {}，本章没有有效状态", entity.name, entity.status),
            }));
        }
    }
    let threads = codex::list_threads(conn, book_id)?;
    let order = range::chapter_order(conn, chapter_id)?;
    let volume = volume_covering(conn, book_id, order)?;
    for thread_id in thread_ids {
        let Some(thread) = threads.iter().find(|thread| &thread.id == thread_id) else {
            continue;
        };
        // 点名的剧情线已经收口或放弃。
        if matches!(thread.status.as_str(), "paid_off" | "abandoned" | "delivered") {
            conflicts.push(json!({
                "type": "thread_closed",
                "name": thread.title,
                "message": format!("剧情线「{}」已{}，不应在本章推进", thread.title,
                    match thread.status.as_str() {
                        "paid_off" => "收口",
                        "abandoned" => "放弃",
                        _ => "交付",
                    }),
            }));
            continue;
        }
        // 点名的剧情线与本章不在同一个卷计划范围内（没有覆盖本章的卷计划时跳过）。
        if let Some(volume) = &volume {
            let anchor = thread
                .last_beat_chapter_id
                .as_deref()
                .or(thread.planted_chapter_id.as_deref());
            if let Some(anchor_id) = anchor {
                let anchor_order = range::chapter_order(conn, anchor_id)?;
                let from_ok = volume
                    .from_order
                    .map(|from| anchor_order >= from)
                    .unwrap_or(true);
                let to_ok = volume
                    .to_order
                    .map(|to| anchor_order <= to)
                    .unwrap_or(true);
                if !from_ok || !to_ok {
                    conflicts.push(json!({
                        "type": "thread_out_of_volume",
                        "name": thread.title,
                        "message": format!(
                            "剧情线「{}」最近活动在第 {} 章，不在本卷（第 {}–{} 章）范围内",
                            thread.title,
                            anchor_order,
                            volume.from_order.unwrap_or(1),
                            volume.to_order.map(|to| to.to_string()).unwrap_or_else(|| "∞".to_string()),
                        ),
                    }));
                }
            }
        }
    }
    // 模型给的名字匹配不上库里记录：丢弃并提示。
    for name in unmatched_entities {
        conflicts.push(json!({
            "type": "unmatched_entity",
            "name": name,
            "message": format!("实体「{name}」在设定集里找不到，已从作战图丢弃"),
        }));
    }
    for title in unmatched_threads {
        conflicts.push(json!({
            "type": "unmatched_thread",
            "name": title,
            "message": format!("剧情线「{title}」在设定集里找不到，已从作战图丢弃"),
        }));
    }
    Ok(conflicts)
}
