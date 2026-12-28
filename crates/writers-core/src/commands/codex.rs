//! codex 用例：CRUD、提案物化、AI 提取与 Agent 工具。
//! 上下文装配已迁至 crate::codex（brief 装配器）；
//! 02 阶段起的账本类命令按数据类别拆在子模块：commands/codex/{alias,fact,...}。

pub mod alias;
pub mod fact;
pub mod knowledge;
pub mod metrics;
pub mod options;
pub mod plan;
pub mod state;
pub mod style;
pub mod summary;
pub mod thread;
pub mod timeline;
pub mod tools;
pub mod writeback;

pub use tools::{codex_agent_tools, codex_read_tools};
pub use writeback::{
    apply_reverse, inbox_groups, is_suppressed, keep_chapter, process_extract_batch, undo_chapter,
    undo_ledger_entry, verify_evidence,
};

use serde_json::{json, Value};

use crate::commands::AppContext;
use crate::llm::ModelGateway;
use crate::shared::dto::*;
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::{codex, usage};

/// 校验章节属于本书并返回章号（order_index + 1）；命令保存与提案物化共用。
pub(crate) fn chapter_order_in_book(
    conn: &rusqlite::Connection,
    book_id: &str,
    chapter_id: &str,
) -> AppResult<i64> {
    let chapter = crate::store::chapter::find(conn, chapter_id)?
        .ok_or_else(|| AppError::NotFound(format!("章节 {chapter_id}")))?;
    if chapter.book_id != book_id {
        return Err(AppError::Validation("章节不属于这本书".to_string()));
    }
    Ok(chapter.order_index + 1)
}

/// 单次提取的提案上限，防止候选队列被一次性灌满。
const EXTRACT_MAX_PROPOSALS: usize = 15;

const CATEGORY_LABELS: &[(&str, &str)] = &[
    ("character", "角色"),
    ("faction", "势力"),
    ("location", "地点"),
    ("item", "物品"),
    ("creature", "生灵"),
    ("concept", "概念"),
];

fn label_of<'a>(table: &[(&'a str, &'a str)], key: &'a str) -> &'a str {
    table
        .iter()
        .find(|(value, _)| *value == key)
        .map(|(_, label)| *label)
        .unwrap_or(key)
}

pub(crate) fn validate_enum(value: &str, allowed: &[&str], label: &str) -> AppResult<()> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(AppError::Validation(format!(
            "未知{label}：{value}（可选：{}）",
            allowed.join("/")
        )))
    }
}

fn normalize_aliases(aliases: &[String]) -> Vec<String> {
    let mut seen = Vec::new();
    for alias in aliases {
        let trimmed = alias.trim().to_string();
        if !trimmed.is_empty() && !seen.iter().any(|item| item == &trimmed) {
            seen.push(trimmed);
        }
    }
    seen
}

/// 枚举中文别名 → 规范值：LLM 常把枚举写成中文（实测出现过「人物」）。
const CATEGORY_ALIASES: &[(&str, &str)] = &[
    ("人物", "character"),
    ("角色", "character"),
    ("势力", "faction"),
    ("组织", "faction"),
    ("地点", "location"),
    ("场景", "location"),
    ("物品", "item"),
    ("道具", "item"),
    ("生灵", "creature"),
    ("生物", "creature"),
    ("概念", "concept"),
    ("设定", "concept"),
];
const ENTRY_KIND_ALIASES: &[(&str, &str)] = &[
    ("人设", "profile"),
    ("外貌", "profile"),
    ("简介", "profile"),
    ("背景", "profile"),
    ("规则", "rule"),
    ("文风", "style"),
    ("风格", "style"),
    ("备注", "note"),
    ("笔记", "note"),
    ("其他", "note"),
];
const RELATION_KIND_ALIASES: &[(&str, &str)] = &[
    ("亲属", "kinship"),
    ("亲缘", "kinship"),
    ("血缘", "kinship"),
    ("隶属", "belonging"),
    ("归属", "belonging"),
    ("结盟", "alliance"),
    ("联盟", "alliance"),
    ("敌对", "hostile"),
    ("社会", "social"),
    ("社交", "social"),
    ("关系", "social"),
];
const EVENT_KIND_ALIASES: &[(&str, &str)] = &[
    ("发现", "found"),
    ("初现", "found"),
    ("堕落", "fall"),
    ("黑化", "fall"),
    ("死亡", "death"),
    ("陨落", "death"),
    ("加入", "join"),
    ("登场", "join"),
    ("离开", "leave"),
    ("退场", "leave"),
    ("突破", "breakthrough"),
    ("其他", "custom"),
];
const FACET_ALIASES: &[(&str, &str)] = &[
    ("身份", "identity"),
    ("外貌", "appearance"),
    ("习惯", "habit"),
    ("能力", "ability"),
    ("行踪", "travel"),
    ("日常", "daily"),
    ("细节", "detail"),
    ("规则", "rule"),
];
const STATE_KEY_ALIASES: &[(&str, &str)] = &[
    ("位置", "location"),
    ("所在地", "location"),
    ("持有", "possession"),
    ("所持", "possession"),
    ("角色", "role"),
    ("职责", "role"),
    ("目标", "goal"),
    ("情绪", "mood"),
    ("健康", "health"),
];
const THREAD_KIND_ALIASES: &[(&str, &str)] = &[
    ("冲突", "conflict"),
    ("矛盾", "conflict"),
    ("伏笔", "foreshadow"),
    ("钩子", "hook"),
    ("悬念", "hook"),
];

/// 归一枚举值：空值给默认（kind 属缺失而非非法），中文别名与大小写
/// 变体映射到规范值；认不出的返回 Err——不合格的提案在入库前就拒绝。
fn normalize_enum(
    value: &str,
    aliases: &[(&str, &str)],
    allowed: &[&str],
    label: &str,
    fallback: Option<&str>,
) -> AppResult<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return match fallback {
            Some(default) => Ok(default.to_string()),
            None => Err(AppError::Validation(format!("{label}不能为空"))),
        };
    }
    let lowered = trimmed.to_ascii_lowercase();
    if allowed.contains(&lowered.as_str()) {
        return Ok(lowered);
    }
    if let Some((_, canonical)) = aliases.iter().find(|(alias, _)| *alias == trimmed) {
        return Ok((*canonical).to_string());
    }
    Err(AppError::Validation(format!(
        "未知{label}：{trimmed}（可选：{}）",
        allowed.join("/")
    )))
}

/// 提案载荷的检验前置：入库与物化共用同一道闸。
/// 归一枚举、修剪空白、校验必填——待确认队列里只该有合格数据，
/// 确认时的物化因此必然成功；存量不合格提案也会在这一步被明确拒绝。
pub(crate) fn normalize_and_validate(payload: &CodexProposalPayload) -> AppResult<CodexProposalPayload> {
    let mut payload = payload.clone();
    match &mut payload {
        CodexProposalPayload::Entity { category, name, aliases, summary, bio, chapter } => {
            *category = normalize_enum(category, CATEGORY_ALIASES, ENTITY_CATEGORIES, "实体类别", None)?;
            let trimmed = name.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("实体名称不能为空".to_string()));
            }
            *name = trimmed;
            *aliases = normalize_aliases(aliases);
            *summary = summary.trim().to_string();
            codex::validate::validate_entity_summary(summary)?;
            *bio = bio.trim().to_string();
            if *chapter < 0 {
                return Err(AppError::Validation("实体来源章号不能为负".to_string()));
            }
        }
        CodexProposalPayload::Fact { entity_name, text, facet, slot, from_chapter, evidence } => {
            *entity_name = entity_name.trim().to_string();
            let trimmed = text.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("事实内容不能为空".to_string()));
            }
            *text = trimmed;
            *facet = normalize_enum(facet, FACET_ALIASES, codex::FACT_FACETS, "事实侧面", Some("detail"))?;
            codex::validate::validate_fact_text(facet, text)?;
            if let Some(value) = slot.as_mut() {
                *value = value.trim().to_string();
            }
            if slot.as_deref() == Some("") {
                *slot = None;
            }
            if *from_chapter < 0 {
                return Err(AppError::Validation("事实生效章号不能为负".to_string()));
            }
            *evidence = evidence.trim().to_string();
        }
        CodexProposalPayload::FactClose { entity_name, text, to_chapter, evidence } => {
            *entity_name = entity_name.trim().to_string();
            let trimmed = text.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("要关闭的事实内容不能为空".to_string()));
            }
            *text = trimmed;
            if *to_chapter < 1 {
                return Err(AppError::Validation("事实过期章号至少为 1".to_string()));
            }
            *evidence = evidence.trim().to_string();
        }
        CodexProposalPayload::State { entity_name, key, value, from_chapter, evidence } => {
            let trimmed = entity_name.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("实体名不能为空".to_string()));
            }
            *entity_name = trimmed;
            *key = normalize_enum(key, STATE_KEY_ALIASES, codex::STATE_KEYS, "状态键", None)?;
            *value = value.trim().to_string();
            if *from_chapter < 0 {
                return Err(AppError::Validation("状态生效章号不能为负".to_string()));
            }
            *evidence = evidence.trim().to_string();
        }
        CodexProposalPayload::Thread { kind, title, summary, parties, planted_chapter, evidence } => {
            *kind = normalize_enum(kind, THREAD_KIND_ALIASES, codex::THREAD_KINDS, "剧情线类型", Some("hook"))?;
            let trimmed = title.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("剧情线标题不能为空".to_string()));
            }
            *title = trimmed;
            *summary = summary.trim().to_string();
            *parties = parties
                .iter()
                .map(|party| party.trim().to_string())
                .filter(|party| !party.is_empty())
                .collect();
            if *planted_chapter < 0 {
                return Err(AppError::Validation("剧情线埋设章号不能为负".to_string()));
            }
            *evidence = evidence.trim().to_string();
        }
        CodexProposalPayload::ThreadBeat { title, chapter, note, evidence } => {
            let trimmed = title.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("剧情线标题不能为空".to_string()));
            }
            *title = trimmed;
            if *chapter < 1 {
                return Err(AppError::Validation("剧情线推进章号至少为 1".to_string()));
            }
            *note = note.trim().to_string();
            *evidence = evidence.trim().to_string();
        }
        CodexProposalPayload::Summary { chapter, summary, ending_mood, threads_touched, evidence } => {
            if *chapter < 1 {
                return Err(AppError::Validation("章摘要的章号至少为 1".to_string()));
            }
            let trimmed = summary.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("章摘要不能为空".to_string()));
            }
            *summary = trimmed;
            codex::validate::validate_chapter_summary(summary)?;
            *ending_mood = ending_mood.trim().to_string();
            *threads_touched = threads_touched
                .iter()
                .map(|title| title.trim().to_string())
                .filter(|title| !title.is_empty())
                .collect();
            *evidence = evidence.trim().to_string();
        }
        CodexProposalPayload::Timeline { chapter, story_time, events, outcome, evidence } => {
            if *chapter < 1 {
                return Err(AppError::Validation("时间线的章号至少为 1".to_string()));
            }
            *story_time = story_time.trim().to_string();
            *events = events
                .iter()
                .map(|event| event.trim().to_string())
                .filter(|event| !event.is_empty())
                .collect();
            *outcome = outcome.trim().to_string();
            *evidence = evidence.trim().to_string();
        }
        CodexProposalPayload::Entry { entity_name, kind, title, content, from_chapter } => {
            let trimmed = entity_name.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("实体名不能为空".to_string()));
            }
            *entity_name = trimmed;
            *kind = normalize_enum(kind, ENTRY_KIND_ALIASES, ENTRY_KINDS, "条目类型", Some("note"))?;
            *title = title.trim().to_string();
            *content = content.trim().to_string();
            if *from_chapter < 0 {
                return Err(AppError::Validation("条目生效章号不能为负".to_string()));
            }
        }
        CodexProposalPayload::EntryClose { entity_name, title, to_chapter } => {
            let trimmed = entity_name.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("实体名不能为空".to_string()));
            }
            *entity_name = trimmed;
            if title.trim().is_empty() {
                return Err(AppError::Validation("条目标题不能为空".to_string()));
            }
            *title = title.trim().to_string();
            if *to_chapter < 1 {
                return Err(AppError::Validation("条目过期章号至少为 1".to_string()));
            }
        }
        CodexProposalPayload::Relation { from_name, to_name, relation, kind, note, evidence, .. } => {
            for (value, label) in [(from_name, "关系起点实体"), (to_name, "关系终点实体"), (relation, "关系描述")] {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation(format!("{label}不能为空")));
                }
                *value = trimmed;
            }
            *kind = normalize_enum(kind, RELATION_KIND_ALIASES, RELATION_KINDS, "关系类型", Some("social"))?;
            *note = note.trim().to_string();
            *evidence = evidence.trim().to_string();
        }
        CodexProposalPayload::Event { entity_name, kind, title, detail, .. } => {
            let trimmed = entity_name.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("实体名不能为空".to_string()));
            }
            *entity_name = trimmed;
            *kind = normalize_enum(kind, EVENT_KIND_ALIASES, EVENT_KINDS, "事件类型", Some("custom"))?;
            *title = title.trim().to_string();
            *detail = detail.trim().to_string();
        }
        CodexProposalPayload::EntityEdit { name, new_name, category, aliases, summary } => {
            let trimmed = name.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("实体名不能为空".to_string()));
            }
            *name = trimmed;
            if let Some(new_name) = new_name {
                let trimmed = new_name.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation("新实体名不能为空".to_string()));
                }
                *new_name = trimmed;
            }
            if let Some(category) = category {
                *category = normalize_enum(
                    category,
                    CATEGORY_ALIASES,
                    ENTITY_CATEGORIES,
                    "实体类别",
                    None,
                )?;
            }
            if let Some(aliases) = aliases {
                *aliases = normalize_aliases(aliases);
            }
            if let Some(summary) = summary {
                *summary = summary.trim().to_string();
                codex::validate::validate_entity_summary(summary)?;
            }
        }
        CodexProposalPayload::EntityDelete { name } => {
            let trimmed = name.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("实体名不能为空".to_string()));
            }
            *name = trimmed;
        }
        CodexProposalPayload::EntryEdit { entity_name, title, new_title, kind, content } => {
            for (value, label) in [(entity_name, "实体名"), (title, "条目标题")] {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation(format!("{label}不能为空")));
                }
                *value = trimmed;
            }
            if let Some(new_title) = new_title {
                let trimmed = new_title.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation("新条目标题不能为空".to_string()));
                }
                *new_title = trimmed;
            }
            if let Some(kind) = kind {
                *kind = normalize_enum(kind, ENTRY_KIND_ALIASES, ENTRY_KINDS, "条目类型", None)?;
            }
            if let Some(content) = content {
                *content = content.trim().to_string();
            }
        }
        CodexProposalPayload::EntryDelete { entity_name, title } => {
            for (value, label) in [(entity_name, "实体名"), (title, "条目标题")] {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation(format!("{label}不能为空")));
                }
                *value = trimmed;
            }
        }
        CodexProposalPayload::RelationEdit { from_name, to_name, relation, new_relation, kind, note } => {
            for (value, label) in [(from_name, "关系起点实体"), (to_name, "关系终点实体"), (relation, "关系描述")] {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation(format!("{label}不能为空")));
                }
                *value = trimmed;
            }
            if let Some(new_relation) = new_relation {
                let trimmed = new_relation.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation("新关系描述不能为空".to_string()));
                }
                *new_relation = trimmed;
            }
            if let Some(kind) = kind {
                *kind = normalize_enum(kind, RELATION_KIND_ALIASES, RELATION_KINDS, "关系类型", None)?;
            }
            if let Some(note) = note {
                *note = note.trim().to_string();
            }
        }
        CodexProposalPayload::RelationDelete { from_name, to_name, relation } => {
            for (value, label) in [(from_name, "关系起点实体"), (to_name, "关系终点实体"), (relation, "关系描述")] {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation(format!("{label}不能为空")));
                }
                *value = trimmed;
            }
        }
        CodexProposalPayload::EventEdit { entity_name, title, new_title, kind, detail, story_time, .. } => {
            for (value, label) in [(entity_name, "实体名"), (title, "事件标题")] {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation(format!("{label}不能为空")));
                }
                *value = trimmed;
            }
            if let Some(new_title) = new_title {
                let trimmed = new_title.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation("新事件标题不能为空".to_string()));
                }
                *new_title = trimmed;
            }
            if let Some(kind) = kind {
                *kind = normalize_enum(kind, EVENT_KIND_ALIASES, EVENT_KINDS, "事件类型", None)?;
            }
            if let Some(detail) = detail {
                *detail = detail.trim().to_string();
            }
            if let Some(story_time) = story_time {
                *story_time = story_time.trim().to_string();
            }
        }
        CodexProposalPayload::EventDelete { entity_name, title } => {
            for (value, label) in [(entity_name, "实体名"), (title, "事件标题")] {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation(format!("{label}不能为空")));
                }
                *value = trimmed;
            }
        }
    }
    Ok(payload)
}

fn parse_aliases(raw: &str) -> Vec<String> {
    serde_json::from_str(raw).unwrap_or_default()
}

fn clip(text: &str, max_chars: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    text.chars().take(max_chars).collect()
}

// ---------- DTO 映射 ----------

pub(crate) fn to_entity_dto(record: &codex::EntityRecord) -> CodexEntityDto {
    CodexEntityDto {
        id: record.id.clone(),
        book_id: record.book_id.clone(),
        category: record.category.clone(),
        name: record.name.clone(),
        aliases: parse_aliases(&record.aliases),
        summary: record.summary.clone(),
        status: record.status.clone(),
        is_pinned: record.is_pinned,
        source: record.source.clone(),
        bio: record.bio.clone(),
        image_ref: record.image_ref.clone(),
        prototype: record.prototype.clone(),
        faction_id: record.faction_id.clone(),
        locked_fields: record.locked_fields.clone(),
        last_chapter: record.last_chapter,
        created_at: record.created_at.clone(),
        updated_at: record.updated_at.clone(),
    }
}

fn to_entry_dto(record: codex::EntryRecord) -> CodexEntryDto {
    CodexEntryDto {
        id: record.id,
        book_id: record.book_id,
        entity_id: record.entity_id,
        kind: record.kind,
        title: record.title,
        content: record.content,
        is_pinned: record.is_pinned,
        from_chapter: record.from_chapter,
        to_chapter: record.to_chapter,
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}

/// 关系 DTO 需要实体名，统一在这里解析（量级小，直接两次查询换名）。
pub(crate) fn to_relation_dto(
    conn: &rusqlite::Connection,
    record: codex::RelationRecord,
) -> AppResult<CodexRelationDto> {
    let name_of = |id: &str| -> AppResult<String> {
        Ok(codex::find_entity(conn, id)?
            .map(|entity| entity.name)
            .unwrap_or_else(|| id.to_string()))
    };
    Ok(CodexRelationDto {
        from_name: name_of(&record.from_id)?,
        to_name: name_of(&record.to_id)?,
        id: record.id,
        book_id: record.book_id,
        from_id: record.from_id,
        to_id: record.to_id,
        relation: record.relation,
        kind: record.kind,
        note: record.note,
        from_chapter: record.from_chapter,
        to_chapter: record.to_chapter,
        from_chapter_id: record.from_chapter_id,
        to_chapter_id: record.to_chapter_id,
        is_secret: record.is_secret,
        evidence: record.evidence,
        locked: record.locked,
        created_at: record.created_at,
        updated_at: record.updated_at,
    })
}

fn to_event_dto(
    conn: &rusqlite::Connection,
    record: codex::EventRecord,
) -> AppResult<CodexEventDto> {
    let entity_name = codex::find_entity(conn, &record.entity_id)?
        .map(|entity| entity.name)
        .unwrap_or_else(|| record.entity_id.clone());
    Ok(CodexEventDto {
        entity_name,
        id: record.id,
        book_id: record.book_id,
        entity_id: record.entity_id,
        kind: record.kind,
        title: record.title,
        detail: record.detail,
        chapter_index: record.chapter_index,
        story_time: record.story_time,
        importance: record.importance,
        created_at: record.created_at,
        updated_at: record.updated_at,
    })
}

pub(crate) fn to_proposal_dto(record: codex::ProposalRecord) -> AppResult<CodexProposalDto> {
    let payload: CodexProposalPayload = serde_json::from_str(&record.payload)
        .map_err(|error| AppError::Internal(format!("提案载荷解析失败：{error}")))?;
    Ok(CodexProposalDto {
        id: record.id,
        book_id: record.book_id,
        payload,
        evidence: record.evidence,
        duplicate_of: record.duplicate_of,
        status: record.status,
        source: record.source,
        created_at: record.created_at,
        updated_at: record.updated_at,
    })
}

// ---------- 实体整包 ----------

impl AppContext {
    // ---------- 实体 / 条目 / 关系 / 历程 CRUD ----------

    pub fn codex_entities(&self, book_id: &str) -> AppResult<Vec<CodexEntityDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::list_entities(conn, book_id))?
            .iter()
            .map(to_entity_dto)
            .collect())
    }

    pub fn save_codex_entity(&self, book_id: &str, input: CodexEntityInput) -> AppResult<CodexEntityDto> {
        validate_enum(&input.category, ENTITY_CATEGORIES, "实体类别")?;
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::Validation("实体名称不能为空".to_string()));
        }
        let status = input.status.unwrap_or_else(|| "active".to_string());
        validate_enum(&status, ENTITY_STATUSES, "实体状态")?;
        let aliases = normalize_aliases(&input.aliases);
        let summary = input.summary.unwrap_or_default().trim().to_string();

        let now = now_iso();
        let record = match &input.id {
            Some(id) => {
                let mut record = self
                    .store
                    .with_conn(|conn| codex::find_entity(conn, id))?
                    .ok_or_else(|| AppError::NotFound(format!("实体 {id}")))?;
                record.category = input.category;
                record.name = name;
                record.aliases = serde_json::to_string(&aliases).unwrap_or_default();
                record.summary = summary;
                record.status = status;
                record.is_pinned = input.is_pinned;
                if let Some(bio) = input.bio {
                    record.bio = bio;
                }
                if input.image_ref.is_some() {
                    record.image_ref = input.image_ref;
                }
                if let Some(prototype) = input.prototype {
                    record.prototype = prototype;
                }
                if input.faction_id.is_some() {
                    record.faction_id = input.faction_id;
                }
                if let Some(locked_fields) = input.locked_fields {
                    record.locked_fields =
                        serde_json::to_string(&locked_fields).unwrap_or_else(|_| "[]".to_string());
                }
                if input.last_chapter.is_some() {
                    record.last_chapter = input.last_chapter;
                }
                record.updated_at = now;
                self.store.with_conn(|conn| codex::update_entity(conn, &record))?;
                record
            }
            None => {
                let record = codex::EntityRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    category: input.category,
                    name,
                    aliases: serde_json::to_string(&aliases).unwrap_or_default(),
                    summary,
                    status,
                    is_pinned: input.is_pinned,
                    source: "manual".to_string(),
                    bio: input.bio.unwrap_or_default(),
                    image_ref: input.image_ref,
                    prototype: input.prototype.unwrap_or_default(),
                    faction_id: input.faction_id,
                    locked_fields: input
                        .locked_fields
                        .map(|fields| serde_json::to_string(&fields).unwrap_or_else(|_| "[]".to_string()))
                        .unwrap_or_else(|| "[]".to_string()),
                    last_chapter: input.last_chapter,
                    first_chapter: input.last_chapter,
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.store.with_conn(|conn| codex::insert_entity(conn, &record))?;
                record
            }
        };
        Ok(to_entity_dto(&record))
    }

    pub fn delete_codex_entity(&self, id: &str) -> AppResult<()> {
        let affected = self.store.with_conn(|conn| codex::delete_entity(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("实体 {id}")));
        }
        Ok(())
    }

    pub fn codex_entries(&self, book_id: &str) -> AppResult<Vec<CodexEntryDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::list_entries(conn, book_id))?
            .into_iter()
            .map(to_entry_dto)
            .collect())
    }

    pub fn save_codex_entry(&self, book_id: &str, input: CodexEntryInput) -> AppResult<CodexEntryDto> {
        validate_enum(&input.kind, ENTRY_KINDS, "条目类型")?;
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err(AppError::Validation("条目标题不能为空".to_string()));
        }
        if let Some(entity_id) = input.entity_id.as_deref() {
            let entity = self
                .store
                .with_conn(|conn| codex::find_entity(conn, entity_id))?
                .ok_or_else(|| AppError::NotFound(format!("实体 {entity_id}")))?;
            if entity.book_id != book_id {
                return Err(AppError::Validation("实体不属于这本书".to_string()));
            }
        }
        let content = input.content.unwrap_or_default();

        let now = now_iso();
        let record = match &input.id {
            Some(id) => {
                let mut record = self
                    .store
                    .with_conn(|conn| codex::find_entry(conn, id))?
                    .ok_or_else(|| AppError::NotFound(format!("条目 {id}")))?;
                record.entity_id = input.entity_id;
                record.kind = input.kind;
                record.title = title;
                record.content = content;
                record.is_pinned = input.is_pinned;
                if let Some(from_chapter) = input.from_chapter {
                    record.from_chapter = from_chapter;
                }
                if let Some(to_chapter) = input.to_chapter {
                    record.to_chapter = Some(to_chapter);
                }
                record.updated_at = now;
                self.store.with_conn(|conn| codex::update_entry(conn, &record))?;
                record
            }
            None => {
                let record = codex::EntryRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    entity_id: input.entity_id,
                    kind: input.kind,
                    title,
                    content,
                    is_pinned: input.is_pinned,
                    from_chapter: input.from_chapter.unwrap_or(0),
                    to_chapter: input.to_chapter,
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.store.with_conn(|conn| codex::insert_entry(conn, &record))?;
                record
            }
        };
        Ok(to_entry_dto(record))
    }

    pub fn delete_codex_entry(&self, id: &str) -> AppResult<()> {
        let affected = self.store.with_conn(|conn| codex::delete_entry(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("条目 {id}")));
        }
        Ok(())
    }

    pub fn codex_relations(&self, book_id: &str) -> AppResult<Vec<CodexRelationDto>> {
        self.store.with_conn(|conn| {
            codex::list_relations(conn, book_id)?
                .into_iter()
                .map(|record| to_relation_dto(conn, record))
                .collect()
        })
    }

    pub fn save_codex_relation(
        &self,
        book_id: &str,
        input: CodexRelationInput,
    ) -> AppResult<CodexRelationDto> {
        validate_enum(&input.kind, RELATION_KINDS, "关系类型")?;
        let relation = input.relation.trim().to_string();
        if relation.is_empty() {
            return Err(AppError::Validation("关系名不能为空".to_string()));
        }
        if input.from_id == input.to_id {
            return Err(AppError::Validation("关系的两端不能是同一实体".to_string()));
        }
        let (from_record, to_record) = self.store.with_conn(|conn| {
            let from = codex::find_entity(conn, &input.from_id)?
                .ok_or_else(|| AppError::NotFound(format!("实体 {}", input.from_id)))?;
            let to = codex::find_entity(conn, &input.to_id)?
                .ok_or_else(|| AppError::NotFound(format!("实体 {}", input.to_id)))?;
            Ok((from, to))
        })?;
        if from_record.book_id != book_id || to_record.book_id != book_id {
            return Err(AppError::Validation("关系两端必须属于同一本书".to_string()));
        }
        // 章节区间（章节 id 口径）：给了章节 id 就换算成章号一并落库，
        // 旧的章号列仍由注入管线使用，两者保持同步。
        let (from_chapter, from_chapter_id) = match &input.from_chapter_id {
            Some(id) => {
                let order = self
                    .store
                    .with_conn(|conn| chapter_order_in_book(conn, book_id, id))?;
                (order, Some(id.clone()))
            }
            None => (input.from_chapter.unwrap_or(0), None),
        };
        let (to_chapter, to_chapter_id) = match &input.to_chapter_id {
            Some(id) => {
                let order = self
                    .store
                    .with_conn(|conn| chapter_order_in_book(conn, book_id, id))?;
                (Some(order), Some(id.clone()))
            }
            None => (None, None),
        };

        let now = now_iso();
        let record = match &input.id {
            Some(id) => {
                let mut record = self
                    .store
                    .with_conn(|conn| codex::find_relation(conn, id))?
                    .ok_or_else(|| AppError::NotFound(format!("关系 {id}")))?;
                record.from_id = input.from_id;
                record.to_id = input.to_id;
                record.relation = relation;
                record.kind = input.kind;
                record.note = input.note.unwrap_or_default();
                if input.from_chapter_id.is_some() || input.from_chapter.is_some() {
                    record.from_chapter = from_chapter;
                    record.from_chapter_id = from_chapter_id;
                }
                if input.to_chapter_id.is_some() {
                    record.to_chapter = to_chapter;
                    record.to_chapter_id = to_chapter_id;
                }
                record.is_secret = input.is_secret;
                if let Some(locked) = input.locked {
                    record.locked = locked;
                }
                if let Some(evidence) = input.evidence {
                    record.evidence = evidence;
                }
                record.updated_at = now;
                self.store.with_conn(|conn| codex::update_relation(conn, &record))?;
                record
            }
            None => {
                let record = codex::RelationRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    from_id: input.from_id,
                    to_id: input.to_id,
                    relation,
                    kind: input.kind,
                    note: input.note.unwrap_or_default(),
                    from_chapter,
                    to_chapter,
                    from_chapter_id,
                    to_chapter_id,
                    is_secret: input.is_secret,
                    evidence: input.evidence.unwrap_or_default(),
                    locked: false,
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.store.with_conn(|conn| codex::insert_relation(conn, &record))?;
                record
            }
        };
        self.store.with_conn(|conn| to_relation_dto(conn, record))
    }

    pub fn delete_codex_relation(&self, id: &str) -> AppResult<()> {
        let affected = self.store.with_conn(|conn| codex::delete_relation(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("关系 {id}")));
        }
        Ok(())
    }

    pub fn codex_events(&self, book_id: &str) -> AppResult<Vec<CodexEventDto>> {
        self.store.with_conn(|conn| {
            codex::list_events(conn, book_id)?
                .into_iter()
                .map(|record| to_event_dto(conn, record))
                .collect()
        })
    }

    pub fn save_codex_event(&self, book_id: &str, input: CodexEventInput) -> AppResult<CodexEventDto> {
        validate_enum(&input.kind, EVENT_KINDS, "事件类型")?;
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err(AppError::Validation("事件标题不能为空".to_string()));
        }
        let entity = self
            .store
            .with_conn(|conn| codex::find_entity(conn, &input.entity_id))?
            .ok_or_else(|| AppError::NotFound(format!("实体 {}", input.entity_id)))?;
        if entity.book_id != book_id {
            return Err(AppError::Validation("实体不属于这本书".to_string()));
        }

        let now = now_iso();
        let record = match &input.id {
            Some(id) => {
                let mut record = self
                    .store
                    .with_conn(|conn| codex::list_events(conn, book_id))?
                    .into_iter()
                    .find(|record| record.id == *id)
                    .ok_or_else(|| AppError::NotFound(format!("事件 {id}")))?;
                record.entity_id = input.entity_id;
                record.kind = input.kind;
                record.title = title;
                record.detail = input.detail.unwrap_or_default();
                record.chapter_index = input.chapter_index;
                record.story_time = input.story_time.unwrap_or_default();
                record.importance = input.importance.unwrap_or(record.importance);
                record.updated_at = now;
                self.store.with_conn(|conn| codex::update_event(conn, &record))?;
                record
            }
            None => {
                let record = codex::EventRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    entity_id: input.entity_id,
                    kind: input.kind,
                    title,
                    detail: input.detail.unwrap_or_default(),
                    chapter_index: input.chapter_index,
                    story_time: input.story_time.unwrap_or_default(),
                    importance: input.importance.unwrap_or(0),
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.store.with_conn(|conn| codex::insert_event(conn, &record))?;
                record
            }
        };
        self.store.with_conn(|conn| to_event_dto(conn, record))
    }

    pub fn delete_codex_event(&self, id: &str) -> AppResult<()> {
        let affected = self
            .store
            .with_conn(|conn| codex::delete_event(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("事件 {id}")));
        }
        Ok(())
    }

    // ---------- 提案 ----------

    pub fn codex_proposals(&self, book_id: &str) -> AppResult<Vec<CodexProposalDto>> {
        self.store
            .with_conn(|conn| codex::list_proposals(conn, book_id, true))?
            .into_iter()
            .map(to_proposal_dto)
            .collect()
    }

    /// 待确认提案清单文本块：拼进 extract 与 chat 提示词，让模型知道队列里
    /// 已有什么，引导它不要重复提交。去重闸口仍是权威兜底，这里只是引导。
    pub fn pending_proposals_block(&self, book_id: &str) -> String {
        const LINE_CLIP_CHARS: usize = 60;
        const MAX_LINES: usize = 30;
        let pending = self
            .store
            .with_conn(|conn| codex::list_proposals(conn, book_id, true))
            .unwrap_or_default();
        if pending.is_empty() {
            return "【当前待确认提案】当前还没有待确认提案，可以正常提交。".to_string();
        }
        let mut lines = vec!["【当前待确认提案】".to_string()];
        for record in pending.iter().take(MAX_LINES) {
            let Ok(payload) = serde_json::from_str::<CodexProposalPayload>(&record.payload) else {
                continue;
            };
            let line = match &payload {
                CodexProposalPayload::Entity { name, category, .. } => {
                    format!("实体「{name}」（{}）", label_of(CATEGORY_LABELS, category))
                }
                CodexProposalPayload::Entry { entity_name, title, .. } => {
                    format!("条目「{title}」（实体：{entity_name}）")
                }
                CodexProposalPayload::EntryClose { entity_name, title, to_chapter } => {
                    format!("条目「{title}」过期至第 {to_chapter} 章（实体：{entity_name}）")
                }
                CodexProposalPayload::Relation { from_name, to_name, relation, .. } => {
                    format!("关系 {from_name}→{to_name}：「{relation}」")
                }
                CodexProposalPayload::Event { entity_name, title, .. } => {
                    format!("事件「{title}」（实体：{entity_name}）")
                }
                CodexProposalPayload::Fact { entity_name, text, .. } => {
                    format!("事实「{text}」（实体：{entity_name}）")
                }
                CodexProposalPayload::FactClose { entity_name, text, to_chapter, .. } => {
                    format!("事实「{text}」过期至第 {to_chapter} 章（实体：{entity_name}）")
                }
                CodexProposalPayload::State { entity_name, key, value, .. } => {
                    format!("状态 {key}={value}（实体：{entity_name}）")
                }
                CodexProposalPayload::Thread { title, .. } => {
                    format!("剧情线「{title}」")
                }
                CodexProposalPayload::ThreadBeat { title, chapter, .. } => {
                    format!("剧情线「{title}」推进到第 {chapter} 章")
                }
                CodexProposalPayload::Summary { chapter, .. } => {
                    format!("第 {chapter} 章摘要")
                }
                CodexProposalPayload::Timeline { chapter, .. } => {
                    format!("第 {chapter} 章时间线")
                }
                CodexProposalPayload::EntityEdit { name, .. } => {
                    format!("修改实体「{name}」")
                }
                CodexProposalPayload::EntityDelete { name } => {
                    format!("删除实体「{name}」")
                }
                CodexProposalPayload::EntryEdit { entity_name, title, .. } => {
                    format!("修改条目「{title}」（实体：{entity_name}）")
                }
                CodexProposalPayload::EntryDelete { entity_name, title } => {
                    format!("删除条目「{title}」（实体：{entity_name}）")
                }
                CodexProposalPayload::RelationEdit { from_name, to_name, relation, .. } => {
                    format!("修改关系 {from_name}→{to_name}：「{relation}」")
                }
                CodexProposalPayload::RelationDelete { from_name, to_name, relation } => {
                    format!("删除关系 {from_name}→{to_name}：「{relation}」")
                }
                CodexProposalPayload::EventEdit { entity_name, title, .. } => {
                    format!("修改事件「{title}」（实体：{entity_name}）")
                }
                CodexProposalPayload::EventDelete { entity_name, title } => {
                    format!("删除事件「{title}」（实体：{entity_name}）")
                }
            };
            lines.push(format!("- {}", clip(&line, LINE_CLIP_CHARS)));
        }
        if pending.len() > MAX_LINES {
            lines.push(format!("（其余 {} 条略）", pending.len() - MAX_LINES));
        }
        lines.push(
            "提交新提案前先对照这份清单：清单里已有的内容不要重复提交（重复会被自动去重）。"
                .to_string(),
        );
        lines.join("\n")
    }

    /// 确认 / 丢弃提案。确认时按类型物化进正式表（patch 允许确认前改字段）。
    pub fn decide_codex_proposal(
        &self,
        book_id: &str,
        proposal_id: &str,
        decision: CodexProposalDecision,
    ) -> AppResult<()> {
        let record = self
            .store
            .with_conn(|conn| codex::find_proposal(conn, proposal_id))?
            .ok_or_else(|| AppError::NotFound(format!("提案 {proposal_id}")))?;
        if record.book_id != book_id {
            return Err(AppError::Validation("提案不属于这本书".to_string()));
        }
        if record.status != "pending" {
            return Err(AppError::Validation("提案已处理过，请刷新列表".to_string()));
        }

        if !decision.confirmed {
            let now = now_iso();
            self.store
                .with_conn(|conn| codex::set_proposal_status(conn, proposal_id, "discarded", &now))?;
            return Ok(());
        }

        let payload = match decision.patch {
            Some(patch) => patch,
            None => serde_json::from_str(&record.payload)
                .map_err(|error| AppError::Internal(format!("提案载荷解析失败：{error}")))?,
        };
        let source = record.source.clone();
        let now = now_iso();
        self.store.with_conn(|conn| {
            materialize(conn, book_id, &payload, &source, &now)
        })?;
        self.store
            .with_conn(|conn| codex::set_proposal_status(conn, proposal_id, "confirmed", &now_iso()))?;
        Ok(())
    }

    // ---------- AI 提取 ----------

    /// 定稿抽取：章节状态改为 final 后由前端触发。一次独立的非流式调用，
    /// 不挂载任何工具（工具清单为空）。正文由后端读取定稿内容。
    pub fn extract_codex(&self, book_id: &str, chapter_id: &str) -> AppResult<ExtractResultDto> {
        let (book_title, chapter_number, chapter_title, content) = self.store.with_conn(|conn| {
            let book = crate::store::book::find(conn, book_id)?
                .map(|row| row.book)
                .ok_or_else(|| AppError::NotFound(format!("书籍 {book_id}")))?;
            let chapter = crate::store::chapter::find(conn, chapter_id)?
                .ok_or_else(|| AppError::NotFound(format!("章节 {chapter_id}")))?;
            if chapter.book_id != book_id {
                return Err(AppError::Validation("章节不属于这本书".to_string()));
            }
            Ok((
                book.title,
                chapter.order_index + 1,
                chapter.title,
                chapter.content,
            ))
        })?;

        // 给模型的内容：定稿正文、上一章摘要、出场实体的现有有效事实与状态、未收口的剧情线。
        let context_block = self.store.with_conn(|conn| {
            Ok(extract_context_block(conn, book_id, chapter_id, chapter_number)?)
        })?;
        let chapter_line = format!("【当前章节】第 {chapter_number} 章 {chapter_title}");
        let task_id = self.background.begin(
            "extract_chapter",
            &format!("提取设定：第 {chapter_number} 章 {chapter_title}"),
        );
        let result = self.extract_codex_from_text(
            book_id,
            book_title,
            &content,
            &chapter_line,
            &context_block,
            Some(chapter_id),
            Some(&task_id),
        );
        self.settle_task(&task_id, "设定提取完成", result)
    }

    /// 草稿抽取：从书级草稿提取设定提案。草稿没有来源章节，
    /// 账目上下文不装配（无上一章可参照），事实的起点与来源章节记空。
    pub fn extract_codex_draft(&self, book_id: &str, draft_id: &str) -> AppResult<ExtractResultDto> {
        let (book_title, title, content) = self.store.with_conn(|conn| {
            let book = crate::store::book::find(conn, book_id)?
                .map(|row| row.book)
                .ok_or_else(|| AppError::NotFound(format!("书籍 {book_id}")))?;
            let draft = crate::store::draft::find(conn, draft_id)?
                .ok_or_else(|| AppError::NotFound(format!("草稿 {draft_id}")))?;
            if draft.book_id != book_id {
                return Err(AppError::Validation("草稿不属于这本书".to_string()));
            }
            Ok((book.title, draft.title, draft.content))
        })?;

        let task_id = self
            .background
            .begin("extract_draft", &format!("提取设定：草稿「{title}」"));
        let result = self.extract_codex_from_text(
            book_id,
            book_title,
            &content,
            &format!("【草稿】{title}"),
            "",
            None,
            Some(&task_id),
        );
        self.settle_task(&task_id, "设定提取完成", result)
    }

    /// 把一次抽取的结果记进后台任务登记表：成功写结果摘要，失败写原因，
    /// 然后原样返回结果（失败照常向上抛，调用方的错误处理不变）。
    fn settle_task(
        &self,
        task_id: &str,
        done_label: &str,
        result: AppResult<ExtractResultDto>,
    ) -> AppResult<ExtractResultDto> {
        match result {
            Ok(outcome) => {
                let _ = self.background.finish(
                    task_id,
                    Ok(&format!(
                        "{done_label}：{pending} 条待确认提案，自动入账 {posted} 条",
                        pending = outcome.pending.len(),
                        posted = outcome.posted,
                    )),
                );
                Ok(outcome)
            }
            Err(error) => {
                let _ = self.background.finish(task_id, Err(&error.to_string()));
                Err(error)
            }
        }
    }

    /// 提取的公共实现：按来源文本做一次非流式调用，解析提案后写回。
    /// `source_chapter_id` 为 None 时走草稿提取的账目口径（事实起点/来源记空）。
    /// `running_task_id` 是这次提取在后台任务登记表里的条目，用来更新阶段说明。
    #[allow(clippy::too_many_arguments)]
    fn extract_codex_from_text(
        &self,
        book_id: &str,
        book_title: String,
        content: &str,
        source_line: &str,
        context_block: &str,
        source_chapter_id: Option<&str>,
        running_task_id: Option<&str>,
    ) -> AppResult<ExtractResultDto> {
        if content.trim().is_empty() {
            return Err(AppError::Validation("这份文字还没有内容，无法提取设定".to_string()));
        }
        let (provider_record, model_record) =
            self.resolve_model_for_slot(ModelSlot::Extract, None)?;
        let gateway = self.gateway_for(&provider_record)?;

        let context_section = if context_block.trim().is_empty() {
            String::new()
        } else {
            format!("{context_block}\n\n")
        };
        let prompt = format!(
            "【作品】《{title}》\n{source_line}\n\n{context_section}【正文】\n{content}\n\n{task}",
            title = book_title,
            content = crate::agent::tail_slice(content, 16000),
            task = EXTRACT_TASK,
        );

        let prompt_tokens = crate::llm::estimate_tokens(&prompt) as i64;
        // 非流式调用中途没有增量，进度按不确定展示，只标明当前阶段。
        let message = format!(
            "模型正在读取正文（约 {} 字）并提取设定…",
            content.chars().count()
        );
        if let Some(task_id) = running_task_id {
            self.background.update(task_id, None, &message);
        }
        let response = gateway.chat(crate::llm::ChatRequest {
            model: model_record.name.clone(),
            temperature: model_record.temperature,
            messages: vec![
                crate::llm::ChatMessage::system(EXTRACT_SYSTEM.to_string()),
                crate::llm::ChatMessage::user(prompt),
            ],
            tools: Vec::new(),
            cancel: None,
            thinking_effort: None,
        })?;

        // 用量：提取也是一次真实调用，落一条 extract 记录。
        let completion_tokens = crate::llm::estimate_tokens(&response.content) as i64;
        let usage_record = usage::UsageRecord {
            id: uuid::Uuid::new_v4().to_string(),
            provider_id: Some(provider_record.id.clone()),
            model_id: Some(model_record.id.clone()),
            model_name: model_record.name.clone(),
            book_id: Some(book_id.to_string()),
            chapter_id: source_chapter_id.map(str::to_string),
            action: "extract".to_string(),
            status: "ok".to_string(),
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens + completion_tokens,
            created_at: now_iso(),
        };
        self.store.with_conn(|conn| usage::insert(conn, &usage_record))?;

        let proposals = parse_extract_output(&response.content, EXTRACT_MAX_PROPOSALS);
        if let Some(task_id) = running_task_id {
            self.background.update(task_id, Some(90), "正在核对原句并写入提案…");
        }
        let outcome = self.store.with_conn(|conn| {
            process_extract_batch(conn, book_id, source_chapter_id, content, proposals)
        })?;
        Ok(ExtractResultDto {
            pending: outcome.pending,
            posted: outcome.posted,
            dropped: outcome.dropped,
        })
    }
}

/// 抽取的账目上下文块：上一章摘要、出场实体的有效事实与状态、未收口的剧情线。
fn extract_context_block(
    conn: &rusqlite::Connection,
    book_id: &str,
    chapter_id: &str,
    chapter_number: i64,
) -> AppResult<String> {
    let mut lines = Vec::new();
    let previous = codex::chapter_id_at_order(conn, book_id, chapter_number - 1)?;
    if let Some(previous_id) = &previous {
        if let Some(summary) = codex::find_chapter_summary(conn, previous_id)? {
            lines.push(format!("【上一章摘要】{}", summary.summary));
        }
    }
    let facts = codex::list_facts_valid_at(conn, book_id, chapter_id)?;
    let states = codex::list_states_valid_at(conn, book_id, chapter_id)?;
    let entities = codex::list_entities(conn, book_id)?;
    let mut fact_lines = Vec::new();
    for fact in &facts {
        let Some(entity_id) = fact.entity_id.as_deref() else {
            continue;
        };
        let Some(entity) = entities.iter().find(|entity| entity.id == entity_id) else {
            continue;
        };
        fact_lines.push(format!("- {}：{}", entity.name, fact.text));
    }
    if !fact_lines.is_empty() {
        lines.push("【现有有效事实】\n".to_string() + &fact_lines.join("\n"));
    }
    let mut state_lines = Vec::new();
    for state in &states {
        let Some(entity) = entities.iter().find(|entity| entity.id == state.entity_id) else {
            continue;
        };
        state_lines.push(format!(
            "- {}：{}={}",
            entity.name,
            state.key,
            state.value
        ));
    }
    if !state_lines.is_empty() {
        lines.push("【现有状态】\n".to_string() + &state_lines.join("\n"));
    }
    let open_threads: Vec<String> = codex::list_threads(conn, book_id)?
        .into_iter()
        .filter(|thread| matches!(thread.status.as_str(), "open" | "advancing"))
        .map(|thread| format!("- 「{}」（{}）{}", thread.title, thread.kind, thread.summary))
        .collect();
    if !open_threads.is_empty() {
        lines.push("【未收口的剧情线】\n".to_string() + &open_threads.join("\n"));
    }
    Ok(lines.join("\n\n"))
}

const EXTRACT_SYSTEM: &str = "你是小说设定集记账员，负责在章节定稿后把正文明确写出的变化记入账本。\
只输出一个 JSON 数组，不要输出数组之外的任何文字。每个元素是一个提案对象，必须带 evidence 字段\
（正文原句，不超过 60 字，必须是正文里逐字出现的内容）。实体引用一律用名字，字段一律 camelCase。\
只提交正文明确写出的事实，推断性内容不提交；与现有事实相同的内容不提交。\
若正文没有值得记账的变化，输出 []。";

const EXTRACT_TASK: &str = r#"请对照【现有有效事实】【现有状态】【未收口的剧情线】，从正文提取本章新产生的账目变化，输出 JSON 数组。提案格式（每条必须带 evidence 原句）：
{"type":"fact","entityName":"沈砚","text":"惯用左手持剑","facet":"habit","slot":null,"fromChapter":当前章号,"evidence":"原句"}
{"type":"state","entityName":"沈砚","key":"location","value":"北境","fromChapter":当前章号,"previous":"旧值","evidence":"原句"}
  状态 key 可选：location/possession/role/goal/mood/health；只提交发生变化的状态，previous 填变化前的值。
{"type":"thread_beat","title":"剧情线标题","chapter":当前章号,"note":"一句话推进","evidence":"原句"}
{"type":"summary","chapter":当前章号,"summary":"本章摘要（不超过300字）","endingMood":"情绪落点","threadsTouched":["触及的剧情线标题"],"evidence":"原句"}
{"type":"timeline","chapter":当前章号,"storyTime":"故事内时间","events":["事件1","事件2"],"outcome":"不可逆变化","evidence":"原句"}
{"type":"entity","category":"character","name":"新角色名","aliases":["别名"],"summary":"一句话简介","chapter":当前章号,"evidence":"原句"}
  只有正文首次登场的新角色/新势力/新地点才提交 entity。
注意：
- 只提交正文明确写出的变化；与【现有有效事实】【现有状态】重复的不要提交；
- facet 可选：identity/appearance/habit/ability/travel/daily/detail/rule；
- 不产出知情类提案；
- 最多 15 条，宁缺毋滥。"#;

/// 宽容解析提取输出：截取首尾方括号内的 JSON 数组，逐条解析，坏条目跳过。
pub fn parse_extract_output(text: &str, max: usize) -> Vec<(CodexProposalPayload, String)> {
    let trimmed = text.trim();
    let (Some(start), Some(end)) = (trimmed.find('['), trimmed.rfind(']')) else {
        return Vec::new();
    };
    if end <= start {
        return Vec::new();
    }
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&trimmed[start..=end]) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|item| {
            let evidence = item
                .get("evidence")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let payload: CodexProposalPayload = serde_json::from_value(item).ok()?;
            Some((payload, evidence))
        })
        .take(max)
        .collect()
}

/// 提案入库结果：正常入队，或命中待确认队列里的重复提案。
#[derive(Debug)]
pub enum InsertOutcome {
    Inserted(codex::ProposalRecord),
    /// 已有的同内容待确认提案 id。
    Duplicate(String),
    /// 去重键被作者屏蔽（以后不要再提）。
    Suppressed,
}

/// 待确认提案的归一重复键：同类型同主体视为同一条提案。
/// 这道闸与来源无关——chat 工具提交与 extract 自动提取两条线都从这里过，
/// 相同内容只会进一次队列。已确认/已丢弃的历史提案不参与比对：
/// 被丢弃的设定之后重新提出是合理的。
pub(crate) fn proposal_dup_key(payload: &CodexProposalPayload) -> String {
    let key = |text: &str| text.trim().to_lowercase();
    match payload {
        CodexProposalPayload::Entity { name, .. } => format!("entity|{}", key(name)),
        CodexProposalPayload::Entry { entity_name, title, from_chapter, .. } => {
            format!("entry|{}|{}|{}", key(entity_name), key(title), from_chapter)
        }
        CodexProposalPayload::EntryClose { entity_name, title, to_chapter } => {
            format!("entry_close|{}|{}|{}", key(entity_name), key(title), to_chapter)
        }
        CodexProposalPayload::Relation { from_name, to_name, relation, .. } => {
            let (from, to) = (key(from_name), key(to_name));
            let (lo, hi) = if from <= to { (from, to) } else { (to, from) };
            format!("relation|{lo}|{hi}|{}", key(relation))
        }
        CodexProposalPayload::Event { entity_name, title, .. } => {
            format!("event|{}|{}", key(entity_name), key(title))
        }
        CodexProposalPayload::Fact { entity_name, slot, text, .. } => {
            format!("fact|{}|{}|{}", key(entity_name), key(slot.as_deref().unwrap_or("")), key(text))
        }
        CodexProposalPayload::FactClose { entity_name, text, to_chapter, .. } => {
            format!("fact_close|{}|{}|{}", key(entity_name), key(text), to_chapter)
        }
        CodexProposalPayload::State { entity_name, key: state_key, from_chapter, .. } => {
            format!("state|{}|{}|{}", key(entity_name), key(state_key), from_chapter)
        }
        CodexProposalPayload::Thread { title, .. } => format!("thread|{}", key(title)),
        CodexProposalPayload::ThreadBeat { title, chapter, .. } => {
            format!("thread_beat|{}|{}", key(title), chapter)
        }
        CodexProposalPayload::Summary { chapter, .. } => format!("summary|{}", chapter),
        CodexProposalPayload::Timeline { chapter, .. } => format!("timeline|{}", chapter),
        CodexProposalPayload::EntityEdit { name, .. } => format!("entity_edit|{}", key(name)),
        CodexProposalPayload::EntityDelete { name } => format!("entity_delete|{}", key(name)),
        CodexProposalPayload::EntryEdit { entity_name, title, .. } => {
            format!("entry_edit|{}|{}", key(entity_name), key(title))
        }
        CodexProposalPayload::EntryDelete { entity_name, title } => {
            format!("entry_delete|{}|{}", key(entity_name), key(title))
        }
        CodexProposalPayload::RelationEdit { from_name, to_name, relation, .. } => {
            let (from, to) = (key(from_name), key(to_name));
            let (lo, hi) = if from <= to { (from, to) } else { (to, from) };
            format!("relation_edit|{lo}|{hi}|{}", key(relation))
        }
        CodexProposalPayload::RelationDelete { from_name, to_name, relation } => {
            let (from, to) = (key(from_name), key(to_name));
            let (lo, hi) = if from <= to { (from, to) } else { (to, from) };
            format!("relation_delete|{lo}|{hi}|{}", key(relation))
        }
        CodexProposalPayload::EventEdit { entity_name, title, .. } => {
            format!("event_edit|{}|{}", key(entity_name), key(title))
        }
        CodexProposalPayload::EventDelete { entity_name, title } => {
            format!("event_delete|{}|{}", key(entity_name), key(title))
        }
    }
}

/// 提案入库闸门（chat 工具与自动提取共用）：归一校验 → 锁定 → 目标存在性 → 屏蔽。
/// 返回归一后的载荷与去重键；载荷命中作者屏蔽名单时返回 None。
pub(crate) fn gate_proposal(
    conn: &rusqlite::Connection,
    book_id: &str,
    payload: &CodexProposalPayload,
) -> AppResult<Option<(CodexProposalPayload, String)>> {
    // 检验前置：不合格的提案在这里拒绝（AI 工具会收到明确错误可重试），
    // 队列里只存归一后的合格数据。
    let payload = normalize_and_validate(payload)?;
    // 锁定规则：关闭类与修改类提案的目标被锁定时拒绝。
    writeback::check_locked(conn, book_id, &payload)?;
    // 目标存在性：修改/删除类提案的目标必须能定位到，指向不存在目标的提案在这里拒绝，
    // 不让确认时必然失败的提案混进待确认队列。
    writeback::check_targets_exist(conn, book_id, &payload)?;
    // 屏蔽检查：作者点过「以后不要再提」的去重键直接丢弃。
    let dedup_key = writeback::proposal_dedup_key(conn, book_id, &payload)?;
    if writeback::is_suppressed(conn, book_id, &dedup_key)? {
        return Ok(None);
    }
    Ok(Some((payload, dedup_key)))
}

/// 与待确认队列的去重比对（exclude_id 用于 update 时排除自己）。
/// 命中返回那条 pending 提案的 id。
fn pending_duplicate(
    conn: &rusqlite::Connection,
    book_id: &str,
    payload: &CodexProposalPayload,
    exclude_id: Option<&str>,
) -> AppResult<Option<String>> {
    let new_key = proposal_dup_key(payload);
    for existing in codex::list_proposals(conn, book_id, true)? {
        if Some(existing.id.as_str()) == exclude_id {
            continue;
        }
        let Ok(existing_payload) = serde_json::from_str::<CodexProposalPayload>(&existing.payload)
        else {
            continue;
        };
        if proposal_dup_key(&existing_payload) == new_key {
            return Ok(Some(existing.id));
        }
    }
    Ok(None)
}

/// entity 提案的疑似已有实体：name 与任一别名按名命中即记 duplicate_of。
fn entity_duplicate_hint(
    conn: &rusqlite::Connection,
    book_id: &str,
    payload: &CodexProposalPayload,
) -> AppResult<Option<String>> {
    match payload {
        CodexProposalPayload::Entity { name, aliases, .. } => {
            for candidate in std::iter::once(name).chain(aliases.iter()) {
                if let Some(entity) = codex::find_entity_by_name(conn, book_id, candidate)? {
                    return Ok(Some(entity.id));
                }
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// 提案入库（含实体类别名去重）：自动提取写回与集成测试共用。
pub fn insert_proposal_record(
    conn: &rusqlite::Connection,
    book_id: &str,
    payload: &CodexProposalPayload,
    evidence: &str,
    source: &str,
) -> AppResult<InsertOutcome> {
    let Some((payload, dedup_key)) = gate_proposal(conn, book_id, payload)? else {
        return Ok(InsertOutcome::Suppressed);
    };
    // 待确认队列去重：与任一 pending 提案的归一键相同即判重。
    if let Some(existing) = pending_duplicate(conn, book_id, &payload, None)? {
        return Ok(InsertOutcome::Duplicate(existing));
    }
    let duplicate_of = entity_duplicate_hint(conn, book_id, &payload)?;
    let record = codex::ProposalRecord {
        id: uuid::Uuid::new_v4().to_string(),
        book_id: book_id.to_string(),
        payload: serde_json::to_string(&payload).unwrap_or_default(),
        evidence: evidence.trim().to_string(),
        duplicate_of,
        status: "pending".to_string(),
        source: source.to_string(),
        dedup_key: if dedup_key.is_empty() { None } else { Some(dedup_key) },
        created_at: now_iso(),
        updated_at: now_iso(),
    };
    codex::insert_proposal(conn, &record)?;
    Ok(InsertOutcome::Inserted(record))
}

/// 提案更新结果：原地更新，或与另一条待确认提案撞键。
#[derive(Debug)]
pub enum UpdateOutcome {
    /// 已按新载荷原地更新（id 与状态不变）。
    Updated(codex::ProposalRecord),
    /// 新载荷与另一条待确认提案重复，本卡未改动；返回对方 id。
    Duplicate(String),
    /// 新载荷命中屏蔽名单：该提案卡已自动丢弃。
    Suppressed,
}

/// 按 ID 原地更新待确认提案的载荷与依据（Agent 纠正提案卡用）。
/// 只允许 pending；新载荷走与入库相同的闸门，重复时不动原卡，屏蔽时自动丢弃。
pub fn update_proposal_record(
    conn: &rusqlite::Connection,
    book_id: &str,
    proposal_id: &str,
    payload: &CodexProposalPayload,
    evidence: &str,
) -> AppResult<UpdateOutcome> {
    let record = codex::find_proposal(conn, proposal_id)?
        .ok_or_else(|| AppError::NotFound(format!("提案 {proposal_id}")))?;
    if record.book_id != book_id {
        return Err(AppError::Validation("提案不属于这本书".to_string()));
    }
    if record.status != "pending" {
        return Err(AppError::Validation(format!(
            "提案已{}（{}），不能再修改",
            match record.status.as_str() {
                "confirmed" => "确认入库",
                "discarded" => "丢弃",
                _ => "处理",
            },
            record.status
        )));
    }
    let Some((payload, dedup_key)) = gate_proposal(conn, book_id, payload)? else {
        // 新内容命中屏蔽名单：这张卡不能改成该内容，按作者意愿直接丢弃。
        codex::set_proposal_status(conn, proposal_id, "discarded", &now_iso())?;
        return Ok(UpdateOutcome::Suppressed);
    };
    // 与其他待确认提案撞键时不更新，让模型自己决定撤掉哪一张。
    if let Some(existing) = pending_duplicate(conn, book_id, &payload, Some(proposal_id))? {
        return Ok(UpdateOutcome::Duplicate(existing));
    }
    let mut record = record;
    record.payload = serde_json::to_string(&payload).unwrap_or_default();
    record.evidence = evidence.trim().to_string();
    record.duplicate_of = entity_duplicate_hint(conn, book_id, &payload)?;
    record.dedup_key = if dedup_key.is_empty() { None } else { Some(dedup_key) };
    record.updated_at = now_iso();
    codex::update_proposal(conn, &record)?;
    Ok(UpdateOutcome::Updated(record))
}

/// 丢弃待确认提案（与作者点「丢弃」同一语义）：只允许 pending，软删保留历史。
/// 注意与屏蔽（suppress）无关——撤回只影响这一张卡。
pub fn discard_proposal_record(
    conn: &rusqlite::Connection,
    book_id: &str,
    proposal_id: &str,
) -> AppResult<()> {
    let record = codex::find_proposal(conn, proposal_id)?
        .ok_or_else(|| AppError::NotFound(format!("提案 {proposal_id}")))?;
    if record.book_id != book_id {
        return Err(AppError::Validation("提案不属于这本书".to_string()));
    }
    if record.status != "pending" {
        return Err(AppError::Validation("提案已处理过，无需再次丢弃".to_string()));
    }
    codex::set_proposal_status(conn, proposal_id, "discarded", &now_iso())
}

// ---------- 提案清单摘要 ----------

/// 待确认提案的一行摘要（Agent 清单工具用，口径与前端候选卡一致）。
pub struct PendingProposalSummary {
    pub id: String,
    pub label: &'static str,
    pub summary: String,
}

/// 提案类型的中文标签（与前端候选卡徽标一致）。
pub fn proposal_type_label(payload: &CodexProposalPayload) -> &'static str {
    match payload {
        CodexProposalPayload::Entity { .. } => "新实体",
        CodexProposalPayload::Entry { .. } => "新条目",
        CodexProposalPayload::EntryClose { .. } => "条目过期",
        CodexProposalPayload::Relation { .. } => "关系变更",
        CodexProposalPayload::Event { .. } => "新事件",
        CodexProposalPayload::Fact { .. } => "新事实",
        CodexProposalPayload::FactClose { .. } => "事实过期",
        CodexProposalPayload::State { .. } => "状态推进",
        CodexProposalPayload::Thread { .. } => "新剧情线",
        CodexProposalPayload::ThreadBeat { .. } => "剧情推进",
        CodexProposalPayload::Summary { .. } => "章摘要",
        CodexProposalPayload::Timeline { .. } => "时间线",
        CodexProposalPayload::EntityEdit { .. } => "改实体",
        CodexProposalPayload::EntityDelete { .. } => "删实体",
        CodexProposalPayload::EntryEdit { .. } => "改条目",
        CodexProposalPayload::EntryDelete { .. } => "删条目",
        CodexProposalPayload::RelationEdit { .. } => "改关系",
        CodexProposalPayload::RelationDelete { .. } => "删关系",
        CodexProposalPayload::EventEdit { .. } => "改事件",
        CodexProposalPayload::EventDelete { .. } => "删事件",
    }
}

/// 提案载荷的一行摘要（与前端候选卡文案同口径）。
pub fn proposal_summary(payload: &CodexProposalPayload) -> String {
    match payload {
        CodexProposalPayload::Entity { name, summary, .. } => {
            if summary.trim().is_empty() {
                format!("实体「{name}」")
            } else {
                format!("实体「{name}」：{}", summary.trim())
            }
        }
        CodexProposalPayload::Entry { entity_name, title, .. } => {
            format!("{entity_name} 的条目「{title}」")
        }
        CodexProposalPayload::EntryClose { entity_name, title, to_chapter } => {
            format!("{entity_name} 条目「{title}」过期于第 {to_chapter} 章")
        }
        CodexProposalPayload::Relation { from_name, to_name, relation, .. } => {
            format!("{from_name} ⇄ {to_name}「{relation}」")
        }
        CodexProposalPayload::Event { entity_name, title, .. } => {
            format!("{entity_name} 事件「{title}」")
        }
        CodexProposalPayload::Fact { entity_name, text, .. } => {
            let subject =
                if entity_name.trim().is_empty() { "全书" } else { entity_name.trim() };
            format!("{subject} 事实「{text}」")
        }
        CodexProposalPayload::FactClose { entity_name, text, to_chapter, .. } => {
            let subject =
                if entity_name.trim().is_empty() { "全书" } else { entity_name.trim() };
            format!("{subject} 事实「{text}」过期于第 {to_chapter} 章")
        }
        CodexProposalPayload::State { entity_name, key, value, .. } => {
            format!("{entity_name} 状态 {key}={value}")
        }
        CodexProposalPayload::Thread { title, .. } => format!("剧情线「{title}」"),
        CodexProposalPayload::ThreadBeat { title, chapter, .. } => {
            format!("剧情线「{title}」推进到第 {chapter} 章")
        }
        CodexProposalPayload::Summary { chapter, .. } => format!("第 {chapter} 章摘要"),
        CodexProposalPayload::Timeline { chapter, .. } => format!("第 {chapter} 章时间线"),
        CodexProposalPayload::EntityEdit { name, new_name, .. } => match new_name {
            Some(new) => format!("改实体「{name}」→「{new}」"),
            None => format!("改实体「{name}」"),
        },
        CodexProposalPayload::EntityDelete { name } => format!("删实体「{name}」"),
        CodexProposalPayload::EntryEdit { entity_name, title, .. } => {
            format!("改 {entity_name} 条目「{title}」")
        }
        CodexProposalPayload::EntryDelete { entity_name, title } => {
            format!("删 {entity_name} 条目「{title}」")
        }
        CodexProposalPayload::RelationEdit { from_name, to_name, relation, new_relation, .. } => {
            match new_relation {
                Some(new) => format!("改 {from_name} ⇄ {to_name}「{relation}」→「{new}」"),
                None => format!("改 {from_name} ⇄ {to_name}「{relation}」"),
            }
        }
        CodexProposalPayload::RelationDelete { from_name, to_name, relation } => {
            format!("删 {from_name} ⇄ {to_name}「{relation}」")
        }
        CodexProposalPayload::EventEdit { entity_name, title, .. } => {
            format!("改 {entity_name} 事件「{title}」")
        }
        CodexProposalPayload::EventDelete { entity_name, title } => {
            format!("删 {entity_name} 事件「{title}」")
        }
    }
}

/// 待确认提案的摘要清单（按提交顺序，与前端面板一致）。
pub fn list_pending_summaries(
    conn: &rusqlite::Connection,
    book_id: &str,
) -> AppResult<Vec<PendingProposalSummary>> {
    let mut rows = Vec::new();
    for record in codex::list_proposals(conn, book_id, true)? {
        let Ok(payload) = serde_json::from_str::<CodexProposalPayload>(&record.payload) else {
            continue;
        };
        rows.push(PendingProposalSummary {
            id: record.id,
            label: proposal_type_label(&payload),
            summary: proposal_summary(&payload),
        });
    }
    Ok(rows)
}

// ---------- 物化 ----------

/// 提案物化：确认时把 payload 写进正式表。关系变更会自动关闭旧的有效关系。
/// 独立成自由函数以便集成测试直接驱动。
pub fn materialize(
    conn: &rusqlite::Connection,
    book_id: &str,
    payload: &CodexProposalPayload,
    source: &str,
    now: &str,
) -> AppResult<()> {
    // 物化前再过一次检验前置：归一枚举并兜住存量不合格提案（中文枚举等），
    // 新入库的提案理论上是干净的，这里只是同一道闸的防御性复用。
    let payload = &normalize_and_validate(payload)?;
    let row_source = if source == "manual" { "manual" } else { "ai_extract" };
    match payload {
        CodexProposalPayload::Entity { category, name, aliases, summary, bio, chapter } => {
            validate_enum(category, ENTITY_CATEGORIES, "实体类别")?;
            let name = name.trim().to_string();
            if name.is_empty() {
                return Err(AppError::Validation("实体名称不能为空".to_string()));
            }
            // 来源章号：新实体把首次/最近出场记为来源章顺序号（章号 0 表示未知）。
            let chapter_order = if *chapter > 0 {
                codex::chapter_id_at_order(conn, book_id, *chapter)?
                    .map(|chapter_id| codex::chapter_order(conn, &chapter_id).ok())
                    .flatten()
            } else {
                None
            };
            codex::insert_entity(
                conn,
                &codex::EntityRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    category: category.clone(),
                    name,
                    aliases: serde_json::to_string(&normalize_aliases(aliases)).unwrap_or_default(),
                    summary: summary.trim().to_string(),
                    status: "active".to_string(),
                    is_pinned: false,
                    source: row_source.to_string(),
                    bio: bio.trim().to_string(),
                    image_ref: None,
                    prototype: String::new(),
                    faction_id: None,
                    locked_fields: "[]".to_string(),
                    last_chapter: chapter_order,
                    first_chapter: chapter_order,
                    created_at: now.to_string(),
                    updated_at: now.to_string(),
                },
            )?;
        }
        CodexProposalPayload::Entry { entity_name, kind, title, content, from_chapter } => {
            validate_enum(kind.as_str(), ENTRY_KINDS, "条目类型")?;
            let entity = codex::find_entity_by_name(conn, book_id, entity_name)?
                .ok_or_else(|| {
                    AppError::Validation(format!("实体「{entity_name}」不存在，请先确认对应实体提案"))
                })?;
            let title = title.trim().to_string();
            // 区间变更语义（与关系一致）：带生效章的新条目会关闭同名旧行，旧描述保留为历史。
            if *from_chapter > 0 {
                for old in codex::list_open_entries_by_title(conn, book_id, &entity.id, &title)? {
                    codex::close_entry(conn, &old.id, from_chapter.saturating_sub(1), now)?;
                }
            }
            codex::insert_entry(
                conn,
                &codex::EntryRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    entity_id: Some(entity.id),
                    kind: kind.clone(),
                    title,
                    content: content.trim().to_string(),
                    is_pinned: false,
                    from_chapter: *from_chapter,
                    to_chapter: None,
                    created_at: now.to_string(),
                    updated_at: now.to_string(),
                },
            )?;
        }
        CodexProposalPayload::EntryClose { entity_name, title, to_chapter } => {
            let entity = codex::find_entity_by_name(conn, book_id, entity_name)?
                .ok_or_else(|| {
                    AppError::Validation(format!("实体「{entity_name}」不存在，请先确认对应实体提案"))
                })?;
            let title = title.trim().to_string();
            let mut closed = 0;
            for old in codex::list_open_entries_by_title(conn, book_id, &entity.id, &title)? {
                codex::close_entry(conn, &old.id, *to_chapter, now)?;
                closed += 1;
            }
            if closed == 0 {
                return Err(AppError::Validation(format!(
                    "实体「{entity_name}」没有未过期的「{title}」条目可关闭"
                )));
            }
        }
        CodexProposalPayload::Relation { from_name, to_name, relation, kind, note, from_chapter, is_secret, evidence } => {
            validate_enum(kind.as_str(), RELATION_KINDS, "关系类型")?;
            let from = codex::find_entity_by_name(conn, book_id, from_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{from_name}」不存在，请先确认对应实体提案"))
            })?;
            let to = codex::find_entity_by_name(conn, book_id, to_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{to_name}」不存在，请先确认对应实体提案"))
            })?;
            if from.id == to.id {
                return Err(AppError::Validation("关系的两端不能是同一实体".to_string()));
            }
            // 关系变更语义：关闭两实体间当前有效的旧关系（含反向），再开新行。
            for old in codex::list_active_between(conn, book_id, &from.id, &to.id)? {
                codex::close_relation(conn, &old.id, from_chapter.saturating_sub(1), now)?;
            }
            // 章号换章节 id（0007 起区间以章节 id 为准）；0 = 从头生效。
            let from_chapter_id = codex::chapter_id_at_order(conn, book_id, *from_chapter)?;
            codex::insert_relation(
                conn,
                &codex::RelationRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    from_id: from.id,
                    to_id: to.id,
                    relation: relation.trim().to_string(),
                    kind: kind.clone(),
                    note: note.trim().to_string(),
                    from_chapter: *from_chapter,
                    to_chapter: None,
                    from_chapter_id,
                    to_chapter_id: None,
                    is_secret: *is_secret,
                    evidence: evidence.trim().to_string(),
                    locked: false,
                    created_at: now.to_string(),
                    updated_at: now.to_string(),
                },
            )?;
        }
        CodexProposalPayload::Event { entity_name, kind, title, detail, chapter_index, story_time } => {
            validate_enum(kind.as_str(), EVENT_KINDS, "事件类型")?;
            let entity = codex::find_entity_by_name(conn, book_id, entity_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{entity_name}」不存在，请先确认对应实体提案"))
            })?;
            codex::insert_event(
                conn,
                &codex::EventRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    entity_id: entity.id.clone(),
                    kind: kind.clone(),
                    title: title.trim().to_string(),
                    detail: detail.trim().to_string(),
                    chapter_index: *chapter_index,
                    story_time: story_time.trim().to_string(),
                    importance: 0,
                    created_at: now.to_string(),
                    updated_at: now.to_string(),
                },
            )?;
            // 生命周期联动：death → dead，fall → destroyed。
            let next_status = match kind.as_str() {
                "death" => Some("dead"),
                "fall" => Some("destroyed"),
                _ => None,
            };
            if let Some(status) = next_status {
                let mut record = entity.clone();
                record.status = status.to_string();
                record.updated_at = now.to_string();
                codex::update_entity(conn, &record)?;
            }
        }
        CodexProposalPayload::Fact { entity_name, text, facet, slot, from_chapter, evidence } => {
            let entity_id = match entity_name.trim() {
                "" => None,
                name => Some(
                    codex::find_entity_by_name(conn, book_id, name)?
                        .ok_or_else(|| {
                            AppError::Validation(format!("实体「{name}」不存在，请先确认对应实体提案"))
                        })?
                        .id,
                ),
            };
            let from_chapter_id = codex::chapter_id_at_order(conn, book_id, *from_chapter)?;
            codex::insert_fact(
                conn,
                &codex::FactRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    entity_id,
                    text: text.trim().to_string(),
                    facet: facet.clone(),
                    slot: slot.clone(),
                    limits: None,
                    from_chapter_id,
                    to_chapter_id: None,
                    source_chapter_id: None,
                    evidence: evidence.trim().to_string(),
                    origin: if row_source == "manual" { "manual" } else { "ai" }.to_string(),
                    locked: false,
                    is_pinned: false,
                    created_at: now.to_string(),
                    updated_at: now.to_string(),
                },
            )?;
        }
        CodexProposalPayload::FactClose { entity_name, text, to_chapter, .. } => {
            let to_chapter_id = codex::chapter_id_at_order(conn, book_id, *to_chapter)?.ok_or_else(|| {
                AppError::Validation(format!("第 {to_chapter} 章不存在，无法关闭事实"))
            })?;
            let order = codex::chapter_order(conn, &to_chapter_id)?;
            let entity_id = match entity_name.trim() {
                "" => None,
                name => Some(
                    codex::find_entity_by_name(conn, book_id, name)?
                        .ok_or_else(|| {
                            AppError::Validation(format!("实体「{name}」不存在，无法关闭事实"))
                        })?
                        .id,
                ),
            };
            let rows = match &entity_id {
                Some(id) => codex::list_facts_by_entity(conn, id)?,
                None => codex::list_facts(conn, book_id)?,
            };
            let mut closed = 0;
            for old in rows {
                if old.text != text.trim() {
                    continue;
                }
                let valid = codex::is_valid_at(
                    conn,
                    old.from_chapter_id.as_deref(),
                    old.to_chapter_id.as_deref(),
                    order,
                )?;
                if !valid {
                    continue;
                }
                let mut record = old.clone();
                record.to_chapter_id = Some(to_chapter_id.clone());
                record.updated_at = now.to_string();
                codex::update_fact(conn, &record)?;
                closed += 1;
            }
            if closed == 0 {
                return Err(AppError::Validation(format!(
                    "没有仍生效的「{text}」事实可关闭"
                )));
            }
        }
        CodexProposalPayload::State { entity_name, key, value, from_chapter, evidence } => {
            let entity = codex::find_entity_by_name(conn, book_id, entity_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{entity_name}」不存在，请先确认对应实体提案"))
            })?;
            let from_chapter_id = codex::chapter_id_at_order(conn, book_id, *from_chapter)?;
            codex::insert_state(
                conn,
                &codex::StateRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    entity_id: entity.id,
                    key: key.clone(),
                    value: value.trim().to_string(),
                    from_chapter_id,
                    to_chapter_id: None,
                    evidence: evidence.trim().to_string(),
                    origin: if row_source == "manual" { "manual" } else { "ai" }.to_string(),
                    locked: false,
                    created_at: now.to_string(),
                    updated_at: now.to_string(),
                },
            )?;
        }
        CodexProposalPayload::Thread { kind, title, summary, parties, planted_chapter, evidence } => {
            // parties 是实体名列表：解析成 id，匹配不上的条目丢弃。
            let mut party_ids = Vec::new();
            for party in parties {
                if let Some(entity) = codex::find_entity_by_name(conn, book_id, party)? {
                    party_ids.push(entity.id);
                }
            }
            let planted_chapter_id = codex::chapter_id_at_order(conn, book_id, *planted_chapter)?;
            codex::insert_thread(
                conn,
                &codex::ThreadRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    kind: kind.clone(),
                    title: title.trim().to_string(),
                    summary: summary.trim().to_string(),
                    parties: serde_json::to_string(&party_ids).unwrap_or_else(|_| "[]".to_string()),
                    planted_chapter_id,
                    due_chapter_id: None,
                    status: "open".to_string(),
                    last_beat_chapter_id: None,
                    delivered_chapter_id: None,
                    beats: "[]".to_string(),
                    created_at: now.to_string(),
                    updated_at: now.to_string(),
                },
            )?;
            let _ = evidence;
        }
        CodexProposalPayload::ThreadBeat { title, chapter, note, .. } => {
            let thread = codex::list_threads(conn, book_id)?
                .into_iter()
                .find(|record| record.title.trim() == title.trim())
                .ok_or_else(|| {
                    AppError::Validation(format!("剧情线「{title}」不存在，请先创建"))
                })?;
            let chapter_id = codex::chapter_id_at_order(conn, book_id, *chapter)?.ok_or_else(|| {
                AppError::Validation(format!("第 {chapter} 章不存在，无法记录推进"))
            })?;
            let mut beats: Vec<Value> = serde_json::from_str(&thread.beats).unwrap_or_default();
            beats.push(json!({ "chapterId": chapter_id, "note": note.trim() }));
            let mut record = thread.clone();
            record.beats = serde_json::to_string(&beats).unwrap_or_else(|_| "[]".to_string());
            record.last_beat_chapter_id = Some(chapter_id);
            if record.status == "open" {
                record.status = "advancing".to_string();
            }
            record.updated_at = now.to_string();
            codex::update_thread(conn, &record)?;
        }
        CodexProposalPayload::Summary { chapter, summary, ending_mood, threads_touched, .. } => {
            let chapter_id = codex::chapter_id_at_order(conn, book_id, *chapter)?.ok_or_else(|| {
                AppError::Validation(format!("第 {chapter} 章不存在，无法写入章摘要"))
            })?;
            // threads_touched 是剧情线标题列表：解析成 id，匹配不上的丢弃。
            let thread_ids: Vec<String> = threads_touched
                .iter()
                .filter_map(|title| {
                    codex::list_threads(conn, book_id)
                        .ok()?
                        .into_iter()
                        .find(|thread| thread.title.trim() == title.trim())
                        .map(|thread| thread.id)
                })
                .collect();
            codex::upsert_chapter_summary(
                conn,
                &codex::ChapterSummaryRecord {
                    chapter_id,
                    book_id: book_id.to_string(),
                    summary: summary.trim().to_string(),
                    ending_mood: ending_mood.trim().to_string(),
                    threads_touched: serde_json::to_string(&thread_ids)
                        .unwrap_or_else(|_| "[]".to_string()),
                    updated_at: now.to_string(),
                },
            )?;
        }
        CodexProposalPayload::Timeline { chapter, story_time, events, outcome, .. } => {
            // 章节还不存在时按章号预埋，等该章写入时间线时合并；不再要求章节已存在。
            let chapter_id = codex::chapter_id_at_order(conn, book_id, *chapter)?;
            codex::upsert_timeline(
                conn,
                &codex::TimelineRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    chapter_id,
                    book_id: book_id.to_string(),
                    chapter_no: *chapter,
                    story_time: story_time.trim().to_string(),
                    events: serde_json::to_string(&events).unwrap_or_else(|_| "[]".to_string()),
                    outcome: outcome.trim().to_string(),
                    updated_at: now.to_string(),
                },
            )?;
        }
        CodexProposalPayload::EntityEdit { name, new_name, category, aliases, summary } => {
            let entity = codex::find_entity_by_name(conn, book_id, name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{name}」不存在，无法编辑"))
            })?;
            let mut record = entity.clone();
            if let Some(new_name) = new_name {
                record.name = new_name.trim().to_string();
            }
            if let Some(category) = category {
                validate_enum(category, ENTITY_CATEGORIES, "实体类别")?;
                record.category = category.clone();
            }
            if let Some(aliases) = aliases {
                record.aliases = serde_json::to_string(&normalize_aliases(aliases)).unwrap_or_default();
            }
            if let Some(summary) = summary {
                record.summary = summary.trim().to_string();
            }
            record.updated_at = now.to_string();
            codex::update_entity(conn, &record)?;
        }
        CodexProposalPayload::EntityDelete { name } => {
            let entity = codex::find_entity_by_name(conn, book_id, name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{name}」不存在，无法删除"))
            })?;
            // 条目/关系/事件随外键级联删除。
            codex::delete_entity(conn, &entity.id)?;
        }
        CodexProposalPayload::EntryEdit { entity_name, title, new_title, kind, content } => {
            let entity = codex::find_entity_by_name(conn, book_id, entity_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{entity_name}」不存在，无法编辑条目"))
            })?;
            if let Some(kind) = kind {
                validate_enum(kind, ENTRY_KINDS, "条目类型")?;
            }
            let rows = codex::list_open_entries_by_title(conn, book_id, &entity.id, title)?;
            if rows.is_empty() {
                return Err(AppError::Validation(format!(
                    "实体「{entity_name}」没有未过期的「{title}」条目可编辑"
                )));
            }
            for mut row in rows {
                if let Some(new_title) = new_title {
                    row.title = new_title.trim().to_string();
                }
                if let Some(kind) = kind {
                    row.kind = kind.clone();
                }
                if let Some(content) = content {
                    row.content = content.trim().to_string();
                }
                row.updated_at = now.to_string();
                codex::update_entry(conn, &row)?;
            }
        }
        CodexProposalPayload::EntryDelete { entity_name, title } => {
            let entity = codex::find_entity_by_name(conn, book_id, entity_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{entity_name}」不存在，无法删除条目"))
            })?;
            let rows = codex::list_open_entries_by_title(conn, book_id, &entity.id, title)?;
            if rows.is_empty() {
                return Err(AppError::Validation(format!(
                    "实体「{entity_name}」没有未过期的「{title}」条目可删除"
                )));
            }
            for row in rows {
                codex::delete_entry(conn, &row.id)?;
            }
        }
        CodexProposalPayload::RelationEdit { from_name, to_name, relation, new_relation, kind, note } => {
            let (from, to) = resolve_relation_ends(conn, book_id, from_name, to_name)?;
            if let Some(kind) = kind {
                validate_enum(kind, RELATION_KINDS, "关系类型")?;
            }
            let rows = codex::list_active_between(conn, book_id, &from.id, &to.id)?
                .into_iter()
                .filter(|row| row.relation == relation.trim())
                .collect::<Vec<_>>();
            if rows.is_empty() {
                return Err(AppError::Validation(format!(
                    "「{from_name}」与「{to_name}」之间没有「{relation}」的有效关系可编辑"
                )));
            }
            for mut row in rows {
                if let Some(new_relation) = new_relation {
                    row.relation = new_relation.trim().to_string();
                }
                if let Some(kind) = kind {
                    row.kind = kind.clone();
                }
                if let Some(note) = note {
                    row.note = note.trim().to_string();
                }
                row.updated_at = now.to_string();
                codex::update_relation(conn, &row)?;
            }
        }
        CodexProposalPayload::RelationDelete { from_name, to_name, relation } => {
            let (from, to) = resolve_relation_ends(conn, book_id, from_name, to_name)?;
            let rows = codex::list_active_between(conn, book_id, &from.id, &to.id)?
                .into_iter()
                .filter(|row| row.relation == relation.trim())
                .collect::<Vec<_>>();
            if rows.is_empty() {
                return Err(AppError::Validation(format!(
                    "「{from_name}」与「{to_name}」之间没有「{relation}」的有效关系可删除"
                )));
            }
            for row in rows {
                codex::delete_relation(conn, &row.id)?;
            }
        }
        CodexProposalPayload::EventEdit { entity_name, title, new_title, kind, detail, chapter_index, story_time } => {
            let entity = codex::find_entity_by_name(conn, book_id, entity_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{entity_name}」不存在，无法编辑事件"))
            })?;
            if let Some(kind) = kind {
                validate_enum(kind, EVENT_KINDS, "事件类型")?;
            }
            let rows = codex::list_events_by_entity(conn, &entity.id)?
                .into_iter()
                .filter(|row| row.title == title.trim())
                .collect::<Vec<_>>();
            if rows.is_empty() {
                return Err(AppError::Validation(format!(
                    "实体「{entity_name}」没有「{title}」事件可编辑"
                )));
            }
            for mut row in rows {
                if let Some(new_title) = new_title {
                    row.title = new_title.trim().to_string();
                }
                if let Some(kind) = kind {
                    row.kind = kind.clone();
                }
                if let Some(detail) = detail {
                    row.detail = detail.trim().to_string();
                }
                if chapter_index.is_some() {
                    row.chapter_index = chapter_index.clone().flatten();
                }
                if let Some(story_time) = story_time {
                    row.story_time = story_time.trim().to_string();
                }
                row.updated_at = now.to_string();
                codex::update_event(conn, &row)?;
            }
        }
        CodexProposalPayload::EventDelete { entity_name, title } => {
            let entity = codex::find_entity_by_name(conn, book_id, entity_name)?.ok_or_else(|| {
                AppError::Validation(format!("实体「{entity_name}」不存在，无法删除事件"))
            })?;
            let rows = codex::list_events_by_entity(conn, &entity.id)?
                .into_iter()
                .filter(|row| row.title == title.trim())
                .collect::<Vec<_>>();
            if rows.is_empty() {
                return Err(AppError::Validation(format!(
                    "实体「{entity_name}」没有「{title}」事件可删除"
                )));
            }
            for row in rows {
                codex::delete_event(conn, &row.id)?;
            }
        }
    }
    Ok(())
}

/// 关系编辑/删除的端点解析：两端实体必须存在且不同。
fn resolve_relation_ends(
    conn: &rusqlite::Connection,
    book_id: &str,
    from_name: &str,
    to_name: &str,
) -> AppResult<(codex::EntityRecord, codex::EntityRecord)> {
    let from = codex::find_entity_by_name(conn, book_id, from_name)?.ok_or_else(|| {
        AppError::Validation(format!("实体「{from_name}」不存在"))
    })?;
    let to = codex::find_entity_by_name(conn, book_id, to_name)?.ok_or_else(|| {
        AppError::Validation(format!("实体「{to_name}」不存在"))
    })?;
    if from.id == to.id {
        return Err(AppError::Validation("关系的两端不能是同一实体".to_string()));
    }
    Ok((from, to))
}

