//! codex 用例：CRUD、注入装配、提案物化、AI 提取与 Agent 工具。

use std::sync::Arc;

use serde_json::{json, Value};

use crate::agent::AgentTool;
use crate::commands::AppContext;
use crate::llm::ModelGateway;
use crate::shared::dto::*;
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::{codex, usage, Store};

/// 注入块总预算：超过即停止追加行，保证不挤占正文上下文。
pub const CODEX_BLOCK_MAX_CHARS: usize = 1_600;
/// 单条摘要/条目在注入块里的截断长度。
const LINE_CLIP: usize = 100;
/// 单次提取的提案上限，防止候选队列被一次性灌满。
const EXTRACT_MAX_PROPOSALS: usize = 10;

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

fn validate_enum(value: &str, allowed: &[&str], label: &str) -> AppResult<()> {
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
fn normalize_and_validate(payload: &CodexProposalPayload) -> AppResult<CodexProposalPayload> {
    let mut payload = payload.clone();
    match &mut payload {
        CodexProposalPayload::Entity { category, name, aliases, summary } => {
            *category = normalize_enum(category, CATEGORY_ALIASES, ENTITY_CATEGORIES, "实体类别", None)?;
            let trimmed = name.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::Validation("实体名称不能为空".to_string()));
            }
            *name = trimmed;
            *aliases = normalize_aliases(aliases);
            *summary = summary.trim().to_string();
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
        CodexProposalPayload::Relation { from_name, to_name, relation, kind, note, .. } => {
            for (value, label) in [(from_name, "关系起点实体"), (to_name, "关系终点实体"), (relation, "关系描述")] {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    return Err(AppError::Validation(format!("{label}不能为空")));
                }
                *value = trimmed;
            }
            *kind = normalize_enum(kind, RELATION_KIND_ALIASES, RELATION_KINDS, "关系类型", Some("social"))?;
            *note = note.trim().to_string();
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

fn to_entity_dto(record: &codex::EntityRecord) -> CodexEntityDto {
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
fn to_relation_dto(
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

fn to_proposal_dto(record: codex::ProposalRecord) -> AppResult<CodexProposalDto> {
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

/// 实体整包：第 N 章时点有效条目 + 有效关系 + 截至 N 章的最近 3 条历程。
fn build_bundle(
    conn: &rusqlite::Connection,
    book_id: &str,
    entity: &codex::EntityRecord,
    chapter: i64,
) -> AppResult<CodexBundle> {
    let entries = codex::list_valid_entries(conn, book_id, chapter)?
        .into_iter()
        .filter(|record| record.entity_id.as_deref() == Some(entity.id.as_str()))
        .map(to_entry_dto)
        .collect();
    let relations = codex::list_valid_relations(conn, book_id, chapter)?
        .into_iter()
        .filter(|record| record.from_id == entity.id || record.to_id == entity.id)
        .map(|record| to_relation_dto(conn, record))
        .collect::<AppResult<Vec<_>>>()?;
    let mut events = codex::list_events(conn, book_id)?
        .into_iter()
        .filter(|record| {
            record.entity_id == entity.id
                && record.chapter_index.map(|index| index <= chapter).unwrap_or(true)
        })
        .collect::<Vec<_>>();
    events.reverse();
    events.truncate(3);
    let events = events
        .into_iter()
        .map(|record| to_event_dto(conn, record))
        .collect::<AppResult<Vec<_>>>()?;
    Ok(CodexBundle {
        entity: to_entity_dto(entity),
        entries,
        relations,
        events,
    })
}

/// 命中判断：实体名或任一别名出现在召回文本里（大小写不敏感）。
fn matches_tail(entity: &codex::EntityRecord, tail_lower: &str) -> bool {
    let mut candidates = vec![entity.name.to_lowercase()];
    candidates.extend(parse_aliases(&entity.aliases).into_iter().map(|a| a.to_lowercase()));
    candidates
        .into_iter()
        .filter(|candidate| !candidate.is_empty())
        .any(|candidate| tail_lower.contains(&candidate))
}

impl AppContext {
    // ---------- 注入装配 ----------

    /// 常驻层 + 召回层装配。返回整包列表（给右栏预览）与最终文本块。
    pub fn build_codex_block(
        &self,
        book_id: &str,
        chapter_index: i64,
        tail_text: &str,
    ) -> AppResult<(Vec<CodexBundle>, String)> {
        let tail_lower = tail_text.to_lowercase();
        self.store.with_conn(|conn| {
            let entities = codex::list_entities(conn, book_id)?;
            let entries = codex::list_valid_entries(conn, book_id, chapter_index)?;

            let mut bundles = Vec::new();
            for entity in &entities {
                let hit = entity.is_pinned || matches_tail(entity, &tail_lower);
                if hit {
                    bundles.push(build_bundle(conn, book_id, entity, chapter_index)?);
                }
            }

            // 常驻的全书级条目排在最前（规则/文风），常驻实体紧随，召回实体殿后。
            let mut lines: Vec<String> = entries
                .iter()
                .filter(|record| record.entity_id.is_none() && record.is_pinned)
                .map(|record| format!("· 【全书】{}：{}", record.title, clip(&record.content, LINE_CLIP)))
                .collect();

            let mut ordered: Vec<&CodexBundle> = bundles.iter().collect();
            // 常驻实体排前面，召回实体殿后（稳定排序保持组内顺序）。
            ordered.sort_by_key(|bundle| !bundle.entity.is_pinned);
            for bundle in ordered {
                let entity = &bundle.entity;
                let mut header = format!(
                    "· {}（{}）",
                    entity.name,
                    label_of(CATEGORY_LABELS, &entity.category)
                );
                if !entity.aliases.is_empty() {
                    header.push_str(&format!("，别名：{}", entity.aliases.join("/")));
                }
                if entity.is_pinned {
                    header.push_str("【常驻】");
                }
                let summary = if entity.summary.trim().is_empty() {
                    bundle
                        .entries
                        .iter()
                        .find(|entry| entry.is_pinned)
                        .map(|entry| entry.content.clone())
                        .unwrap_or_default()
                } else {
                    entity.summary.clone()
                };
                header.push_str(&format!("：{}", clip(&summary, LINE_CLIP)));
                lines.push(header);

                // 条目标题行：模型据此知道该实体有哪些条目，才能发起过期提案。
                if !bundle.entries.is_empty() {
                    let text = bundle
                        .entries
                        .iter()
                        .map(|entry| entry.title.as_str())
                        .collect::<Vec<_>>()
                        .join("；");
                    lines.push(format!("  条目：{text}"));
                }

                if !bundle.relations.is_empty() {
                    let other_of = |relation: &CodexRelationDto, entity_id: &str| {
                        if relation.from_id == entity_id {
                            format!("{}={}", relation.to_name, relation.relation)
                        } else {
                            format!("{}={}", relation.from_name, relation.relation)
                        }
                    };
                    let text = bundle
                        .relations
                        .iter()
                        .map(|relation| other_of(relation, &entity.id))
                        .collect::<Vec<_>>()
                        .join("；");
                    lines.push(format!("  关系：{text}"));
                }
                if !bundle.events.is_empty() {
                    let text = bundle
                        .events
                        .iter()
                        .map(|event| match event.chapter_index {
                            Some(chapter) => format!("第{chapter}章 {}", event.title),
                            None => format!("{}（前史）", event.title),
                        })
                        .collect::<Vec<_>>()
                        .join("；");
                    lines.push(format!("  近事：{text}"));
                }
            }

            // 总预算：按行追加，超限即止。
            let mut block = String::new();
            for line in lines {
                if block.chars().count() + line.chars().count() + 1 > CODEX_BLOCK_MAX_CHARS {
                    break;
                }
                if !block.is_empty() {
                    block.push('\n');
                }
                block.push_str(&line);
            }
            Ok((bundles, block))
        })
    }

    /// 右栏注入预览：复用装配逻辑，tail 由前端传入（章节标题 + 正文尾部）。
    pub fn codex_preview(
        &self,
        book_id: &str,
        chapter_id: &str,
        tail_text: &str,
    ) -> AppResult<CodexPreviewDto> {
        let chapter_index = self.store.with_conn(|conn| {
            crate::store::chapter::find(conn, chapter_id)?
                .map(|chapter| chapter.order_index + 1)
                .ok_or_else(|| AppError::NotFound(format!("章节 {chapter_id}")))
        })?;
        let (bundles, block) = self.build_codex_block(book_id, chapter_index, tail_text)?;
        Ok(CodexPreviewDto { bundles, block })
    }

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
                record.from_chapter = input.from_chapter.unwrap_or(record.from_chapter);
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
                    from_chapter: input.from_chapter.unwrap_or(0),
                    to_chapter: None,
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

    /// 新提案入库：实体类提案做别名去重（命中记 duplicate_of），
    /// 与待确认队列里同内容的提案重复时跳过，其余直接入队。
    /// 返回 None 表示命中待确认队列里的重复提案，未入库。
    fn insert_proposal(
        &self,
        book_id: &str,
        payload: &CodexProposalPayload,
        evidence: &str,
        source: &str,
    ) -> AppResult<Option<CodexProposalDto>> {
        let record = self.store.with_conn(|conn| {
            Ok(match insert_proposal_record(conn, book_id, payload, evidence, source)? {
                InsertOutcome::Inserted(record) => Some(record),
                InsertOutcome::Duplicate(_) => None,
            })
        })?;
        record.map(|record| to_proposal_dto(record)).transpose()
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

    /// direct 非流式调用：从正文提取设定提案，全部进候选队列等确认。
    /// 模型一律走 extract 槽位的默认配置，不跟随聊天面板的手动选择。
    pub fn extract_codex(
        &self,
        book_id: &str,
        chapter_id: &str,
        chapter_content: &str,
    ) -> AppResult<Vec<CodexProposalDto>> {
        let (book_record, chapter_record) = self.store.with_conn(|conn| {
            let book = crate::store::book::find(conn, book_id)?
                .map(|row| row.book)
                .ok_or_else(|| AppError::NotFound(format!("书籍 {book_id}")))?;
            let chapter = crate::store::chapter::find(conn, chapter_id)?
                .ok_or_else(|| AppError::NotFound(format!("章节 {chapter_id}")))?;
            if chapter.book_id != book_id {
                return Err(AppError::Validation("章节不属于这本书".to_string()));
            }
            Ok((book, chapter))
        })?;
        let (provider_record, model_record) =
            self.resolve_model_for_slot(ModelSlot::Extract, None)?;
        let gateway = self.gateway_for(&provider_record)?;

        let chapter_number = chapter_record.order_index + 1;
        let content = if chapter_content.trim().is_empty() {
            chapter_record.content.as_str()
        } else {
            chapter_content
        };
        if content.trim().is_empty() {
            return Err(AppError::Validation("本章还没有正文，无法提取设定".to_string()));
        }

        let prompt = format!(
            "【作品】《{title}》\n【当前章节】第 {number} 章 {chapter}\n【正文】\n{content}\n\n{pending_block}\n\n{task}",
            title = book_record.title,
            number = chapter_number,
            chapter = chapter_record.title,
            content = crate::agent::tail_slice(content, 4000),
            pending_block = self.pending_proposals_block(book_id),
            task = EXTRACT_TASK,
        );

        let prompt_tokens = crate::llm::estimate_tokens(&prompt) as i64;
        let started = std::time::Instant::now();
        let response = gateway.chat(crate::llm::ChatRequest {
            model: model_record.name.clone(),
            temperature: model_record.temperature,
            messages: vec![
                crate::llm::ChatMessage::system(EXTRACT_SYSTEM.to_string()),
                crate::llm::ChatMessage::user(prompt),
            ],
            tools: Vec::new(),
            cancel: None,
        })?;
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let _ = elapsed_ms;

        // 用量：提取也是一次真实调用，落一条 extract 记录。
        let completion_tokens = crate::llm::estimate_tokens(&response.content) as i64;
        let usage_record = usage::UsageRecord {
            id: uuid::Uuid::new_v4().to_string(),
            provider_id: Some(provider_record.id.clone()),
            model_id: Some(model_record.id.clone()),
            model_name: model_record.name.clone(),
            book_id: Some(book_id.to_string()),
            chapter_id: Some(chapter_id.to_string()),
            action: "extract".to_string(),
            status: "ok".to_string(),
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens + completion_tokens,
            created_at: now_iso(),
        };
        self.store.with_conn(|conn| usage::insert(conn, &usage_record))?;

        let proposals = parse_extract_output(&response.content, EXTRACT_MAX_PROPOSALS);
        let mut inserted = Vec::new();
        for (payload, evidence) in proposals {
            match self.insert_proposal(book_id, &payload, &evidence, "extract") {
                Ok(Some(dto)) => inserted.push(dto),
                // 检验前置拒绝的单条（枚举不识别等）与待确认队列里的重复项
                // 都跳过，不毁掉整轮提取。
                Ok(None) | Err(AppError::Validation(_)) => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(inserted)
    }
}

const EXTRACT_SYSTEM: &str = "你是小说设定集助理，负责从正文里提取设定变更。只输出一个 JSON 数组，\
不要输出数组之外的任何文字。每个元素是一个提案对象，必须带 evidence 字段（原文依据，不超过 60 字）。\
实体引用一律用名字。category 可选：character/faction/location/item/creature/concept；\
entry 的 kind 可选：profile/rule/style/note；relation 的 kind 可选：kinship/belonging/alliance/hostile/social；\
event 的 kind 可选：found/fall/death/join/leave/breakthrough/custom。\
若正文没有值得记录的设定信息，输出 []。";

const EXTRACT_TASK: &str = "请从正文提取值得进入设定集的变更，输出 JSON 数组。提案格式（字段用 camelCase）：
{\"type\":\"entity\",\"category\":\"character\",\"name\":\"陈默\",\"aliases\":[\"老陈\"],\"summary\":\"一句话简介\",\"evidence\":\"依据\"}
{\"type\":\"entry\",\"entityName\":\"陈默\",\"kind\":\"profile\",\"title\":\"外貌\",\"content\":\"描述\",\"evidence\":\"依据\"}
{\"type\":\"relation\",\"fromName\":\"A\",\"toName\":\"B\",\"relation\":\"师徒\",\"kind\":\"belonging\",\"fromChapter\":当前章号,\"evidence\":\"依据\"}
{\"type\":\"event\",\"entityName\":\"A\",\"kind\":\"death\",\"title\":\"陨落\",\"detail\":\"经过\",\"chapterIndex\":当前章号,\"evidence\":\"依据\"}
注意：新实体先给 entity 提案；只在关系发生变化（如反目、结盟）时给 relation 提案；不要重复提取已知信息，
也不要提交【当前待确认提案】清单里已有的内容（同一提案的依据或措辞不同也算重复）。";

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
pub enum InsertOutcome {
    Inserted(codex::ProposalRecord),
    /// 已有的同内容待确认提案 id。
    Duplicate(String),
}

/// 待确认提案的归一重复键：同类型同主体视为同一条提案。
/// 这道闸与来源无关——chat 工具提交与 extract 自动提取两条线都从这里过，
/// 相同内容只会进一次队列。已确认/已丢弃的历史提案不参与比对：
/// 被丢弃的设定之后重新提出是合理的。
fn proposal_dup_key(payload: &CodexProposalPayload) -> String {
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

/// 提案入库（含实体类别名去重）：AppContext 与 propose_codex 工具共用。
fn insert_proposal_record(
    conn: &rusqlite::Connection,
    book_id: &str,
    payload: &CodexProposalPayload,
    evidence: &str,
    source: &str,
) -> AppResult<InsertOutcome> {
    // 检验前置：不合格的提案在这里拒绝（AI 工具会收到明确错误可重试），
    // 队列里只存归一后的合格数据。
    let payload = &normalize_and_validate(payload)?;
    // 待确认队列去重：与任一 pending 提案的归一键相同即判重。
    let new_key = proposal_dup_key(payload);
    let pending = codex::list_proposals(conn, book_id, true)?;
    for existing in pending {
        let Ok(existing_payload) = serde_json::from_str::<CodexProposalPayload>(&existing.payload)
        else {
            continue;
        };
        if proposal_dup_key(&existing_payload) == new_key {
            return Ok(InsertOutcome::Duplicate(existing.id));
        }
    }
    let duplicate_of = match payload {
        CodexProposalPayload::Entity { name, aliases, .. } => {
            let mut hit = None;
            for candidate in std::iter::once(name).chain(aliases.iter()) {
                if let Some(entity) = codex::find_entity_by_name(conn, book_id, candidate)? {
                    hit = Some(entity.id);
                    break;
                }
            }
            hit
        }
        _ => None,
    };
    let record = codex::ProposalRecord {
        id: uuid::Uuid::new_v4().to_string(),
        book_id: book_id.to_string(),
        payload: serde_json::to_string(payload).unwrap_or_default(),
        evidence: evidence.trim().to_string(),
        duplicate_of,
        status: "pending".to_string(),
        source: source.to_string(),
        created_at: now_iso(),
        updated_at: now_iso(),
    };
    codex::insert_proposal(conn, &record)?;
    Ok(InsertOutcome::Inserted(record))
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
        CodexProposalPayload::Entity { category, name, aliases, summary } => {
            validate_enum(category, ENTITY_CATEGORIES, "实体类别")?;
            let name = name.trim().to_string();
            if name.is_empty() {
                return Err(AppError::Validation("实体名称不能为空".to_string()));
            }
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
        CodexProposalPayload::Relation { from_name, to_name, relation, kind, note, from_chapter } => {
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

// ---------- Agent 工具 ----------

/// react 模式的设定集工具集。输入一律是 JSON 对象，book_id 必填。
pub fn codex_agent_tools(store: Arc<Store>) -> Vec<Box<dyn AgentTool>> {
    let mut tools = codex_read_tools(Arc::clone(&store));
    tools.push(Box::new(ProposeCodexTool { store: Arc::clone(&store) }));
    tools.push(Box::new(EditCodexTool { store: Arc::clone(&store) }));
    tools.push(Box::new(DeleteCodexTool { store }));
    tools
}

/// 设定集只读查询工具：码字模式可查证设定，但无提案/修改权限。
pub fn codex_read_tools(store: Arc<Store>) -> Vec<Box<dyn AgentTool>> {
    vec![
        Box::new(SearchCodexTool { store: Arc::clone(&store) }),
        Box::new(GetEntityTool { store: Arc::clone(&store) }),
        Box::new(GraphSnapshotTool { store }),
    ]
}

fn tool_input(input: &str) -> AppResult<Value> {
    serde_json::from_str::<Value>(input.trim())
        .map_err(|_| AppError::Validation("工具入参需要是 JSON 对象".to_string()))
}

fn tool_book(value: &Value) -> AppResult<&str> {
    value
        .get("book_id")
        .and_then(Value::as_str)
        .filter(|book| !book.trim().is_empty())
        .ok_or_else(|| AppError::Validation("工具入参缺少 book_id".to_string()))
}

struct SearchCodexTool {
    store: Arc<Store>,
}

impl AgentTool for SearchCodexTool {
    fn name(&self) -> &str {
        "search_codex"
    }

    fn description(&self) -> &str {
        "按关键词搜索设定集。入参 JSON：{\"book_id\":\"...\",\"query\":\"关键词\"}，返回匹配的实体与条目摘要。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "query": {"type": "string", "description": "搜索关键词"}
            },
            "required": ["book_id", "query"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        let query = value
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| AppError::Validation("缺少 query".to_string()))?
            .to_lowercase();
        self.store.with_conn(|conn| {
            let mut hits = Vec::new();
            for entity in codex::list_entities(conn, &book_id)? {
                let haystack = format!(
                    "{} {} {}",
                    entity.name.to_lowercase(),
                    entity.aliases.to_lowercase(),
                    entity.summary.to_lowercase()
                );
                if haystack.contains(&query) {
                    hits.push(json!({
                        "source": "entity",
                        "name": entity.name,
                        "category": entity.category,
                        "summary": entity.summary,
                    }));
                }
            }
            for entry in codex::list_entries(conn, &book_id)? {
                let haystack = format!("{} {}", entry.title.to_lowercase(), entry.content.to_lowercase());
                if haystack.contains(&query) {
                    let entity_name = entry
                        .entity_id
                        .as_deref()
                        .map(|id| codex::find_entity(conn, id).ok().flatten().map(|e| e.name));
                    hits.push(json!({
                        "source": "entry",
                        "entity": entity_name.flatten().unwrap_or_default(),
                        "title": entry.title,
                        "content": clip(&entry.content, LINE_CLIP),
                    }));
                }
            }
            hits.truncate(10);
            Ok(serde_json::to_string(&hits).unwrap_or_else(|_| "[]".to_string()))
        })
    }
}

struct GetEntityTool {
    store: Arc<Store>,
}

impl AgentTool for GetEntityTool {
    fn name(&self) -> &str {
        "get_entity"
    }

    fn description(&self) -> &str {
        "按名字或别名取实体整包（条目/有效关系/近事）。入参 JSON：{\"book_id\":\"...\",\"name\":\"实体名\"}。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "name": {"type": "string", "description": "实体名称或别名"}
            },
            "required": ["book_id", "name"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| AppError::Validation("缺少 name".to_string()))?;
        self.store.with_conn(|conn| {
            let entity = codex::find_entity_by_name(conn, &book_id, name)?
                .ok_or_else(|| AppError::NotFound(format!("实体 {name}")))?;
            // 工具查询取「最新时点」：用大章号让所有未关闭关系都视为有效。
            let bundle = build_bundle(conn, &book_id, &entity, i64::MAX / 2)?;
            serde_json::to_string(&bundle)
                .map_err(|error| AppError::Internal(format!("序列化失败：{error}")))
        })
    }
}

struct GraphSnapshotTool {
    store: Arc<Store>,
}

impl AgentTool for GraphSnapshotTool {
    fn name(&self) -> &str {
        "graph_snapshot"
    }

    fn description(&self) -> &str {
        "取某章时点的关系图快照（各实体状态 + 有效关系）。入参 JSON：{\"book_id\":\"...\",\"chapter\":12}，chapter 缺省取最新。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "chapter": {"type": "integer", "description": "章节序号，缺省取最新"}
            },
            "required": ["book_id"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        self.store.with_conn(|conn| {
            let entities = codex::list_entities(conn, &book_id)?;
            let events = codex::list_events(conn, &book_id)?;
            let latest = events
                .iter()
                .filter_map(|event| event.chapter_index)
                .max()
                .unwrap_or(1);
            let chapter = value
                .get("chapter")
                .and_then(Value::as_i64)
                .unwrap_or(latest)
                .max(0);

            // 各实体在第 N 章的生死：取 chapter <= N 的最后一条终态事件。
            let mut entity_rows = Vec::new();
            for entity in &entities {
                let mut status = entity.status.clone();
                for event in events
                    .iter()
                    .filter(|event| {
                        event.entity_id == entity.id
                            && event
                                .chapter_index
                                .map(|index| index <= chapter)
                                .unwrap_or(true)
                    })
                    .collect::<Vec<_>>()
                    .iter()
                {
                    match event.kind.as_str() {
                        "death" => status = "dead".to_string(),
                        "fall" => status = "destroyed".to_string(),
                        "found" | "join" | "leave" | "breakthrough" => {
                            if status == "archived" {
                                status = "active".to_string()
                            }
                        }
                        _ => {}
                    }
                }
                entity_rows.push(json!({
                    "name": entity.name,
                    "category": entity.category,
                    "status": status,
                }));
            }

            let relations = codex::list_valid_relations(conn, &book_id, chapter)?
                .into_iter()
                .map(|record| {
                    Ok(json!({
                        "from": codex::find_entity(conn, &record.from_id)?
                            .map(|entity| entity.name)
                            .unwrap_or_else(|| record.from_id.clone()),
                        "to": codex::find_entity(conn, &record.to_id)?
                            .map(|entity| entity.name)
                            .unwrap_or_else(|| record.to_id.clone()),
                        "relation": record.relation,
                        "kind": record.kind,
                    }))
                })
                .collect::<AppResult<Vec<_>>>()?;

            serde_json::to_string(&json!({ "chapter": chapter, "entities": entity_rows, "relations": relations }))
                .map_err(|error| AppError::Internal(format!("序列化失败：{error}")))
        })
    }
}

struct ProposeCodexTool {
    store: Arc<Store>,
}

impl AgentTool for ProposeCodexTool {
    fn name(&self) -> &str {
        "propose_codex"
    }

    fn description(&self) -> &str {
        "提交设定变更提案（新实体/新条目/条目过期/关系变更/新事件），写入待确认队列，不直接修改设定。\
         入参 JSON：{\"book_id\":\"...\",\"evidence\":\"依据\",...提案字段}。\
         五种提案的字段示例（字段一律 camelCase）：\
         实体 {\"type\":\"entity\",\"category\":\"character\",\"name\":\"陈默\",\"aliases\":[\"老陈\"],\"summary\":\"一句话简介\"}，\
         category 必填，可选 character/faction/location/item/creature/concept；\
         条目 {\"type\":\"entry\",\"entityName\":\"陈默\",\"kind\":\"profile\",\"title\":\"身份\",\"content\":\"描述\",\"fromChapter\":12}，\
         fromChapter 为起始生效章号，省略表示从头生效；身份/状态随剧情变化时，\
         用带 fromChapter 的新条目替换旧条目（物化会自动把同名旧条目关到前一章），旧描述保留为历史；\
         条目过期 {\"type\":\"entry_close\",\"entityName\":\"陈默\",\"title\":\"身份\",\"toChapter\":11}，\
         toChapter 为条目最后生效的章号（含），如主角第 12 章毕业则传 11，第 12 章起不再注入；\
         关系 {\"type\":\"relation\",\"fromName\":\"A\",\"toName\":\"B\",\"relation\":\"师徒\",\"kind\":\"belonging\",\"fromChapter\":1}；\
         事件 {\"type\":\"event\",\"entityName\":\"A\",\"kind\":\"death\",\"title\":\"陨落\",\"detail\":\"经过\",\"chapterIndex\":1}。\
         kind 可选值：条目 profile/rule/style/note；关系 kinship/belonging/alliance/hostile/social；\
         事件 found/fall/death/join/leave/breakthrough/custom。\
         相同内容的提案会被自动去重，返回 duplicate 时不要再次提交。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "evidence": {"type": "string", "description": "一句话依据"},
                "type": {"type": "string", "description": "提案类型：entity/entry/entry_close/relation/event"},
                "category": {"type": "string", "description": "entity 必填：character/faction/location/item/creature/concept"},
                "name": {"type": "string", "description": "entity：实体名称"},
                "aliases": {"type": "array", "items": {"type": "string"}, "description": "entity：别名列表"},
                "summary": {"type": "string", "description": "entity：一句话简介"},
                "entity_name": {"type": "string", "description": "entry/event：所属实体名（entityName）"},
                "kind": {"type": "string", "description": "entry/relation/event 的类型枚举，见工具说明"},
                "title": {"type": "string", "description": "entry/event：标题"},
                "content": {"type": "string", "description": "entry：条目内容"},
                "detail": {"type": "string", "description": "event：事件经过"},
                "from_name": {"type": "string", "description": "relation：起点实体名（fromName）"},
                "to_name": {"type": "string", "description": "relation：终点实体名（toName）"},
                "relation": {"type": "string", "description": "relation：关系描述（如 师徒）"},
                "note": {"type": "string", "description": "relation：备注"},
                "from_chapter": {"type": "integer", "description": "entry/relation：起始生效章号（fromChapter）"},
                "to_chapter": {"type": "integer", "description": "entry_close：条目最后生效章号（toChapter，含）"},
                "chapter_index": {"type": "integer", "description": "event：事件发生的章号（chapterIndex）"},
                "story_time": {"type": "string", "description": "event：故事内时间"}
            },
            "required": ["book_id", "evidence", "type"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        submit_proposal_call(&self.store, input)
    }
}

/// 三个提案工具（propose/edit/delete）共用的提交逻辑：解析载荷、去重入库、回执。
fn submit_proposal_call(store: &Store, input: &str) -> AppResult<String> {
    let value = tool_input(input)?;
    let book_id = tool_book(&value)?.to_string();
    let evidence = value
        .get("evidence")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let payload: CodexProposalPayload = serde_json::from_value(value.clone())
        .map_err(|error| AppError::Validation(format!("提案格式不合法：{error}")))?;
    let output = store.with_conn(|conn| {
        Ok(match insert_proposal_record(conn, &book_id, &payload, &evidence, "chat")? {
            InsertOutcome::Inserted(record) => json!({ "ok": true, "proposal_id": record.id }),
            // 重复不是错误：给模型明确回执，避免它把这当失败反复重试。
            InsertOutcome::Duplicate(existing) => json!({
                "ok": true,
                "duplicate": true,
                "proposal_id": existing,
                "message": "相同内容的提案已在待确认队列中，无需重复提交。"
            }),
        })
    })?;
    Ok(output.to_string())
}

struct EditCodexTool {
    store: Arc<Store>,
}

impl AgentTool for EditCodexTool {
    fn name(&self) -> &str {
        "edit_codex"
    }

    fn description(&self) -> &str {
        "提交设定修改提案（改实体/改条目/改关系/改事件），写入待确认队列，作者确认后生效，不直接修改设定。\
         只提交要改的字段，未给出的字段保持不变。提交前先用 get_entity 查现状，避免盲目修改。\
         入参 JSON：{\"book_id\":\"...\",\"evidence\":\"依据\",...修改字段}。\
         四种修改的字段示例（字段一律 camelCase）：\
         改实体 {\"type\":\"entity_edit\",\"name\":\"陈默\",\"newName\":\"陈墨\",\"summary\":\"新简介\",\"aliases\":[\"老陈\"],\"category\":\"character\"}，\
         name 定位实体，newName 改名，summary/aliases/category 只给要改的；\
         改条目 {\"type\":\"entry_edit\",\"entityName\":\"陈默\",\"title\":\"身份\",\"newTitle\":\"新标题\",\"content\":\"新内容\",\"kind\":\"profile\"}，\
         title 定位未过期条目，newTitle/content/kind 只给要改的；\
         改关系 {\"type\":\"relation_edit\",\"fromName\":\"A\",\"toName\":\"B\",\"relation\":\"师徒\",\"newRelation\":\"敌对\",\"kind\":\"hostile\",\"note\":\"备注\"}，\
         relation 定位两实体间当前有效的同名关系；\
         改事件 {\"type\":\"event_edit\",\"entityName\":\"A\",\"title\":\"陨落\",\"newTitle\":\"新标题\",\"detail\":\"新经过\",\"chapterIndex\":3}。\
         kind 可选值同 propose_codex。相同内容的提案会被自动去重。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "evidence": {"type": "string", "description": "一句话依据"},
                "type": {"type": "string", "description": "修改类型：entity_edit/entry_edit/relation_edit/event_edit"},
                "name": {"type": "string", "description": "entity_edit：定位的实体名"},
                "new_name": {"type": "string", "description": "entity_edit：新实体名（newName）"},
                "category": {"type": "string", "description": "entity_edit：新类别"},
                "aliases": {"type": "array", "items": {"type": "string"}, "description": "entity_edit：新别名列表"},
                "summary": {"type": "string", "description": "entity_edit：新简介"},
                "entity_name": {"type": "string", "description": "entry_edit/event_edit：所属实体名（entityName）"},
                "title": {"type": "string", "description": "entry_edit/event_edit：定位的标题"},
                "new_title": {"type": "string", "description": "新标题（newTitle）"},
                "kind": {"type": "string", "description": "entry_edit/relation_edit/event_edit：新类型枚举，见工具说明"},
                "content": {"type": "string", "description": "entry_edit：新条目内容"},
                "from_name": {"type": "string", "description": "relation_edit：起点实体名（fromName）"},
                "to_name": {"type": "string", "description": "relation_edit：终点实体名（toName）"},
                "relation": {"type": "string", "description": "relation_edit：定位的关系描述"},
                "new_relation": {"type": "string", "description": "relation_edit：新关系描述（newRelation）"},
                "note": {"type": "string", "description": "relation_edit：新备注"},
                "detail": {"type": "string", "description": "event_edit：新事件经过"},
                "chapter_index": {"type": "integer", "description": "event_edit：新事件章号（chapterIndex）"},
                "story_time": {"type": "string", "description": "event_edit：新故事内时间（storyTime）"}
            },
            "required": ["book_id", "evidence", "type"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        submit_proposal_call(&self.store, input)
    }
}

struct DeleteCodexTool {
    store: Arc<Store>,
}

impl AgentTool for DeleteCodexTool {
    fn name(&self) -> &str {
        "delete_codex"
    }

    fn description(&self) -> &str {
        "提交设定删除提案（删实体/删条目/删关系/删事件），写入待确认队列，作者确认后生效，不直接修改设定。\
         删除是硬删除：删实体会连带删掉它的条目、关系与事件；剧情演进导致的过期请用 propose_codex 的 entry_close，\
         不要用本工具。提交前先用 get_entity 查现状。\
         入参 JSON：{\"book_id\":\"...\",\"evidence\":\"依据\",...定位字段}。\
         四种删除的字段示例（字段一律 camelCase）：\
         删实体 {\"type\":\"entity_delete\",\"name\":\"陈默\"}；\
         删条目 {\"type\":\"entry_delete\",\"entityName\":\"陈默\",\"title\":\"身份\"}，删该实体未过期的同名条目；\
         删关系 {\"type\":\"relation_delete\",\"fromName\":\"A\",\"toName\":\"B\",\"relation\":\"师徒\"}，删两实体间该关系；\
         删事件 {\"type\":\"event_delete\",\"entityName\":\"A\",\"title\":\"陨落\"}。\
         相同内容的提案会被自动去重。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "evidence": {"type": "string", "description": "一句话依据"},
                "type": {"type": "string", "description": "删除类型：entity_delete/entry_delete/relation_delete/event_delete"},
                "name": {"type": "string", "description": "entity_delete：实体名"},
                "entity_name": {"type": "string", "description": "entry_delete/event_delete：所属实体名（entityName）"},
                "title": {"type": "string", "description": "entry_delete/event_delete：定位的标题"},
                "from_name": {"type": "string", "description": "relation_delete：起点实体名（fromName）"},
                "to_name": {"type": "string", "description": "relation_delete：终点实体名（toName）"},
                "relation": {"type": "string", "description": "relation_delete：定位的关系描述"}
            },
            "required": ["book_id", "evidence", "type"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        submit_proposal_call(&self.store, input)
    }
}
