//! Agent 检索工具（04 阶段）：按当前章取值、返回完整内容、不截断。
//! 码字与讨论模式共用只读清单；搭设/全能在只读清单之上追加提案工具。
//!
//! 共同约定：
//! - 当前章号由装配时注入，模型不传章号；显式传入的 chapter 不得大于当前章。
//! - 区间一律由章节 id 换算成章号展示（如「第 3 章起生效」）。
//! - 单个工具返回不超过 `TOOL_RESULT_TOKENS`，超出时减少条数并附提示。

use std::sync::Arc;

use rusqlite::Connection;
use serde_json::{json, Value};

use super::{
    discard_proposal_record, insert_proposal_record, list_pending_summaries, update_proposal_record,
    InsertOutcome, UpdateOutcome,
};
use crate::agent::AgentTool;
use crate::commands::codex::options::codex_knowledge_enabled;
use crate::codex::brief::{label_of, state_key_label, FACET_LABELS};
use crate::llm::estimate_tokens;
use crate::shared::dto::{CodexProposalPayload, CodexThreadBeat};
use crate::shared::error::{AppError, AppResult};
use crate::store::codex::{self, range};
use crate::store::Store;

/// 单个工具返回的 token 上限（estimate_tokens 口径）。
const TOOL_RESULT_TOKENS: usize = 1_000;
/// search_facts 单次返回的事实条数上限。
const SEARCH_FACTS_MAX_ITEMS: usize = 10;

/// react 模式的设定集工具集：只读检索 + 提案 + 提案卡管理（搭设/全能用）。
pub fn codex_agent_tools(store: Arc<Store>, current_chapter: usize) -> Vec<Box<dyn AgentTool>> {
    let mut tools = codex_read_tools(Arc::clone(&store), current_chapter);
    tools.push(Box::new(ProposeCodexTool { store: Arc::clone(&store) }));
    tools.push(Box::new(EditCodexTool { store: Arc::clone(&store) }));
    tools.push(Box::new(DeleteCodexTool { store: Arc::clone(&store) }));
    tools.push(Box::new(ListPendingProposalsTool { store: Arc::clone(&store) }));
    tools.push(Box::new(UpdateProposalTool { store: Arc::clone(&store) }));
    tools.push(Box::new(DiscardProposalTool { store }));
    tools
}

/// 设定集只读检索工具：讨论模式共用，无提案/修改权限。
pub fn codex_read_tools(store: Arc<Store>, current_chapter: usize) -> Vec<Box<dyn AgentTool>> {
    vec![
        Box::new(SearchFactsTool { store: Arc::clone(&store), current_chapter }),
        Box::new(GetEntityTool { store: Arc::clone(&store), current_chapter }),
        Box::new(GetThreadTool { store: Arc::clone(&store) }),
        Box::new(ListThreadsTool { store: Arc::clone(&store) }),
        Box::new(GetTimelineTool { store: Arc::clone(&store) }),
        Box::new(WhoKnowsTool { store }),
    ]
}

// ---------- 入参解析 ----------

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

fn tool_str(value: &Value, key: &str) -> AppResult<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AppError::Validation(format!("缺少 {key}")))
}

fn tool_opt_int(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(Value::as_i64)
}

/// 解析目标章号：缺省取当前章；显式传入的章号不得大于当前章。
fn resolve_chapter(value: &Value, current_chapter: usize) -> AppResult<i64> {
    match tool_opt_int(value, "chapter") {
        None => Ok(current_chapter as i64),
        Some(chapter) if chapter < 1 => {
            Err(AppError::Validation("chapter 需要 >= 1".to_string()))
        }
        Some(chapter) if chapter > current_chapter as i64 => Err(AppError::Validation(format!(
            "chapter 不能大于当前章（当前第 {current_chapter} 章）"
        ))),
        Some(chapter) => Ok(chapter),
    }
}

fn chapter_id_of(conn: &Connection, book_id: &str, no: i64) -> AppResult<String> {
    range::chapter_id_at_order(conn, book_id, no)?.ok_or_else(|| {
        AppError::Validation(format!("第 {no} 章不存在"))
    })
}

/// 区间标签：由章节 id 换算成章号（「第 3 章起生效」「第 3–10 章生效」等）。
fn range_label(conn: &Connection, from: Option<&str>, to: Option<&str>) -> AppResult<String> {
    let order_of = |id: &str| -> AppResult<i64> { range::chapter_order(conn, id) };
    Ok(match (from, to) {
        (None, None) => "全书生效".to_string(),
        (Some(id), None) => format!("第 {} 章起生效", order_of(id)?),
        (None, Some(id)) => format!("至第 {} 章生效", order_of(id)?),
        (Some(from_id), Some(to_id)) => {
            let from = order_of(from_id)?;
            let to = order_of(to_id)?;
            if from == to {
                format!("第 {from} 章生效")
            } else {
                format!("第 {from}–{to} 章生效")
            }
        }
    })
}

fn fact_item(conn: &Connection, record: &codex::FactRecord) -> AppResult<Value> {
    Ok(json!({
        "facet": record.facet,
        "facetLabel": label_of(FACET_LABELS, &record.facet),
        "text": record.text,
        "limits": record
            .limits
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok()),
        "range": range_label(
            conn,
            record.from_chapter_id.as_deref(),
            record.to_chapter_id.as_deref(),
        )?,
    }))
}

fn fits(value: &Value) -> bool {
    estimate_tokens(&value.to_string()) <= TOOL_RESULT_TOKENS
}

// ---------- search_facts ----------

struct SearchFactsTool {
    store: Arc<Store>,
    current_chapter: usize,
}

impl AgentTool for SearchFactsTool {
    fn name(&self) -> &str {
        "search_facts"
    }

    fn description(&self) -> &str {
        "按实体名或别名检索该实体在当前章有效的原子事实（完整文本 + 生效区间 + limits）。\
         入参 JSON：{\"book_id\":\"...\",\"query\":\"实体名或别名\"}，关键词至少两个字。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "query": {"type": "string", "description": "实体名或别名（精确匹配），至少两个字"}
            },
            "required": ["book_id", "query"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        let query = tool_str(&value, "query")?;
        if query.chars().count() < 2 {
            return Err(AppError::Validation("关键词至少需要两个字".to_string()));
        }
        self.store.with_conn(|conn| {
            let chapter_id = chapter_id_of(conn, &book_id, self.current_chapter as i64)?;
            let matched = match_entities(conn, &book_id, &query)?;
            if matched.is_empty() {
                return Ok(
                    "没有匹配的实体：search_facts 按实体名或别名精确检索，试试人物的名字或别名。"
                        .to_string(),
                );
            }
            let facts = codex::list_facts_valid_at(conn, &book_id, &chapter_id)?;

            // 按实体分组、逐条累加，超预算或超条数即停并附提示。
            let mut groups: Vec<Value> = Vec::new();
            let mut count = 0usize;
            let mut truncated = false;
            for entity in &matched {
                let mut items: Vec<Value> = Vec::new();
                let mut stop = false;
                for fact in facts
                    .iter()
                    .filter(|fact| fact.entity_id.as_deref() == Some(entity.id.as_str()))
                {
                    if count >= SEARCH_FACTS_MAX_ITEMS {
                        truncated = true;
                        stop = true;
                        break;
                    }
                    let item = fact_item(conn, fact)?;
                    items.push(item);
                    count += 1;
                    let probe = json!({
                        "entities": groups_with(&groups, entity, &items),
                    });
                    if !fits(&probe) {
                        items.pop();
                        truncated = true;
                        stop = true;
                        break;
                    }
                }
                if !items.is_empty() {
                    groups.push(json!({
                        "name": entity.name,
                        "category": entity.category,
                        "facts": items,
                    }));
                }
                if stop {
                    break;
                }
            }
            if groups.is_empty() {
                return Ok(format!(
                    "实体「{query}」在当前章没有生效的事实。"
                ));
            }
            let mut output = json!({ "entities": groups });
            if truncated {
                output["note"] = json!("还有更多结果，请缩小关键词");
            }
            Ok(output.to_string())
        })
    }
}

/// 试探序列化用：把尚在累积的组拼进 groups 副本。
fn groups_with(groups: &[Value], entity: &codex::EntityRecord, items: &[Value]) -> Vec<Value> {
    let mut merged = groups.to_vec();
    merged.push(json!({
        "name": entity.name,
        "category": entity.category,
        "facts": items,
    }));
    merged
}

/// 按实体名 / aliases JSON / 别名表精确匹配（大小写不敏感，不做子串包含）。
fn match_entities(
    conn: &Connection,
    book_id: &str,
    query: &str,
) -> AppResult<Vec<codex::EntityRecord>> {
    let entities = codex::list_entities(conn, book_id)?;
    let target = query.trim().to_lowercase();
    let mut matched: Vec<codex::EntityRecord> = Vec::new();
    let push = |entity: codex::EntityRecord, matched: &mut Vec<codex::EntityRecord>| {
        if !matched.iter().any(|item| item.id == entity.id) {
            matched.push(entity);
        }
    };
    for entity in entities.iter().cloned() {
        if entity.name.trim().to_lowercase() == target
            || serde_json::from_str::<Vec<String>>(&entity.aliases)
                .unwrap_or_default()
                .iter()
                .any(|alias| alias.trim().to_lowercase() == target)
        {
            push(entity, &mut matched);
        }
    }
    let mut stmt = conn.prepare("SELECT entity_id, alias FROM codex_alias WHERE book_id = ?1")?;
    let pairs = stmt
        .query_map([book_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (entity_id, alias) in &pairs {
        if alias.trim().to_lowercase() == target {
            if let Some(entity) = entities.iter().cloned().find(|e| &e.id == entity_id) {
                push(entity, &mut matched);
            }
        }
    }
    Ok(matched)
}

// ---------- get_entity ----------

struct GetEntityTool {
    store: Arc<Store>,
    current_chapter: usize,
}

impl AgentTool for GetEntityTool {
    fn name(&self) -> &str {
        "get_entity"
    }

    fn description(&self) -> &str {
        "取某实体在指定章时点的完整资料：简介、别名、有效事实、状态、一跳关系与小传。\
         入参 JSON：{\"book_id\":\"...\",\"name\":\"实体名或别名\",\"chapter\":5}，\
         chapter 缺省为当前章，不能大于当前章。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "name": {"type": "string", "description": "实体名称或任一别名"},
                "chapter": {"type": "integer", "description": "章号，缺省为当前章，不能大于当前章"}
            },
            "required": ["book_id", "name"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        let name = tool_str(&value, "name")?;
        let chapter = resolve_chapter(&value, self.current_chapter)?;
        self.store.with_conn(|conn| {
            let chapter_id = chapter_id_of(conn, &book_id, chapter)?;
            let entity = codex::find_entity_by_name(conn, &book_id, &name)?
                .ok_or_else(|| AppError::NotFound(format!("实体 {name}")))?;

            let facts = codex::list_facts_valid_at(conn, &book_id, &chapter_id)?
                .into_iter()
                .filter(|fact| fact.entity_id.as_deref() == Some(entity.id.as_str()))
                .map(|fact| fact_item(conn, &fact))
                .collect::<AppResult<Vec<_>>>()?;
            let states = codex::list_states_valid_at(conn, &book_id, &chapter_id)?
                .into_iter()
                .filter(|state| state.entity_id == entity.id)
                .map(|state| {
                    Ok(json!({
                        "key": state.key,
                        "keyLabel": state_key_label(&state.key),
                        "value": state.value,
                        "range": range_label(
                            conn,
                            state.from_chapter_id.as_deref(),
                            state.to_chapter_id.as_deref(),
                        )?,
                    }))
                })
                .collect::<AppResult<Vec<_>>>()?;
            let relations = codex::list_relations_valid_at(conn, &book_id, &chapter_id)?
                .into_iter()
                .filter(|relation| relation.from_id == entity.id || relation.to_id == entity.id)
                .map(|relation| {
                    let name_of = |id: &str| -> AppResult<String> {
                        Ok(codex::find_entity(conn, id)?
                            .map(|row| row.name)
                            .unwrap_or_else(|| id.to_string()))
                    };
                    Ok(json!({
                        "from": name_of(&relation.from_id)?,
                        "to": name_of(&relation.to_id)?,
                        "relation": relation.relation,
                        "kind": relation.kind,
                        "note": relation.note,
                        "isSecret": relation.is_secret,
                        "range": range_label(
                            conn,
                            relation.from_chapter_id.as_deref(),
                            relation.to_chapter_id.as_deref(),
                        )?,
                    }))
                })
                .collect::<AppResult<Vec<_>>>()?;
            let aliases = codex::list_aliases_by_entity(conn, &entity.id)?
                .into_iter()
                .map(|alias| alias.alias)
                .collect::<Vec<_>>();

            let mut output = json!({
                "chapter": chapter,
                "name": entity.name,
                "category": entity.category,
                "status": entity.status,
                "summary": entity.summary,
                "aliases": aliases,
                "bio": entity.bio,
                "facts": facts,
                "states": states,
                "relations": relations,
            });
            // 超预算时先减关系，再减状态，事实（核心资料）最后减。
            let mut note = None;
            while !fits(&output) {
                if !pop_from(&mut output, &["relations", "states", "facts"]) {
                    break;
                }
                note = Some("内容较多，已省略部分条目；可用 search_facts 按关键词缩小范围。");
            }
            if let Some(note) = note {
                output["note"] = json!(note);
            }
            Ok(output.to_string())
        })
    }
}

/// 按给定键的顺序从数组字段尾部弹出一条；全部为空时返回 false。
fn pop_from(output: &mut Value, keys: &[&str]) -> bool {
    for key in keys {
        if let Some(items) = output.get_mut(*key).and_then(Value::as_array_mut) {
            if !items.is_empty() {
                items.pop();
                return true;
            }
        }
    }
    false
}

// ---------- get_thread / list_threads ----------

/// 实体 id 列表（parties JSON）解析为名字，查不到时回退 id。
fn party_names(conn: &Connection, parties: &str) -> AppResult<Vec<String>> {
    let ids: Vec<String> = serde_json::from_str(parties).unwrap_or_default();
    ids.iter()
        .map(|id| {
            Ok(codex::find_entity(conn, id)?
                .map(|entity| entity.name)
                .unwrap_or_else(|| id.clone()))
        })
        .collect()
}

/// 章节 id 换算章号，查不到时返回 null。
fn chapter_no_or_null(conn: &Connection, chapter_id: &Option<String>) -> Value {
    match chapter_id.as_deref().map(|id| range::chapter_order(conn, id)) {
        Some(Ok(no)) => json!(no),
        _ => Value::Null,
    }
}

struct GetThreadTool {
    store: Arc<Store>,
}

impl AgentTool for GetThreadTool {
    fn name(&self) -> &str {
        "get_thread"
    }

    fn description(&self) -> &str {
        "取剧情线详情与全部推进记录（每一拍的章号与一句话）。\
         入参 JSON：{\"book_id\":\"...\",\"thread_id\":\"...\"}，thread_id 可用 list_threads 查询。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "thread_id": {"type": "string", "description": "剧情线 id"}
            },
            "required": ["book_id", "thread_id"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        let thread_id = tool_str(&value, "thread_id")?;
        self.store.with_conn(|conn| {
            let thread = codex::find_thread(conn, &thread_id)?
                .ok_or_else(|| AppError::NotFound(format!("剧情线 {thread_id}")))?;
            if thread.book_id != book_id {
                return Err(AppError::Validation("剧情线不属于这本书".to_string()));
            }
            let beats: Vec<Value> =
                serde_json::from_str::<Vec<CodexThreadBeat>>(&thread.beats)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|beat| {
                        json!({
                            "chapter": chapter_no_or_null(conn, &beat.chapter_id),
                            "note": beat.note,
                        })
                    })
                    .collect();
            let output = json!({
                "id": thread.id,
                "kind": thread.kind,
                "title": thread.title,
                "summary": thread.summary,
                "status": thread.status,
                "parties": party_names(conn, &thread.parties)?,
                "plantedChapter": chapter_no_or_null(conn, &thread.planted_chapter_id),
                "dueChapter": chapter_no_or_null(conn, &thread.due_chapter_id),
                "lastBeatChapter": chapter_no_or_null(conn, &thread.last_beat_chapter_id),
                "deliveredChapter": chapter_no_or_null(conn, &thread.delivered_chapter_id),
                "beats": beats,
            });
            Ok(output.to_string())
        })
    }
}

struct ListThreadsTool {
    store: Arc<Store>,
}

impl AgentTool for ListThreadsTool {
    fn name(&self) -> &str {
        "list_threads"
    }

    fn description(&self) -> &str {
        "列剧情线（矛盾 conflict / 伏笔 foreshadow / 看点 hook）。\
         入参 JSON：{\"book_id\":\"...\",\"status\":\"open|advancing|paid_off|abandoned|delivered\"}，\
         status 缺省列全部。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "status": {"type": "string", "description": "按状态过滤，缺省列全部"}
            },
            "required": ["book_id"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        let status = value.get("status").and_then(Value::as_str).map(str::trim);
        self.store.with_conn(|conn| {
            let threads = match status.filter(|text| !text.is_empty()) {
                None => codex::list_threads(conn, &book_id)?,
                Some(status) => {
                    if !codex::THREAD_STATUSES.contains(&status) {
                        return Err(AppError::Validation(format!(
                            "status 只支持 {}",
                            codex::THREAD_STATUSES.join("/")
                        )));
                    }
                    codex::list_threads_by_status(conn, &book_id, status)?
                }
            };
            let rows = threads
                .iter()
                .map(|thread| {
                    Ok(json!({
                        "id": thread.id,
                        "kind": thread.kind,
                        "title": thread.title,
                        "summary": thread.summary,
                        "status": thread.status,
                        "parties": party_names(conn, &thread.parties)?,
                        "dueChapter": chapter_no_or_null(conn, &thread.due_chapter_id),
                        "lastBeatChapter": chapter_no_or_null(conn, &thread.last_beat_chapter_id),
                    }))
                })
                .collect::<AppResult<Vec<_>>>()?;
            Ok(json!({ "threads": rows }).to_string())
        })
    }
}

// ---------- get_timeline ----------

struct GetTimelineTool {
    store: Arc<Store>,
}

impl AgentTool for GetTimelineTool {
    fn name(&self) -> &str {
        "get_timeline"
    }

    fn description(&self) -> &str {
        "取章节区间内每章的故事内时间、事件与结果。\
         入参 JSON：{\"book_id\":\"...\",\"fromChapter\":3,\"toChapter\":8}。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "fromChapter": {"type": "integer", "description": "起始章号（含）"},
                "toChapter": {"type": "integer", "description": "结束章号（含）"}
            },
            "required": ["book_id", "fromChapter", "toChapter"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        let from = tool_opt_int(&value, "fromChapter")
            .filter(|no| *no >= 1)
            .ok_or_else(|| AppError::Validation("fromChapter 需要 >= 1".to_string()))?;
        let to = tool_opt_int(&value, "toChapter")
            .filter(|no| *no >= from)
            .ok_or_else(|| AppError::Validation("toChapter 不能小于 fromChapter".to_string()))?;
        self.store.with_conn(|conn| {
            let mut items: Vec<Value> = Vec::new();
            let mut truncated = false;
            for no in from..=to {
                // 章节还没创建时也能取到按章号预埋的时间线。
                let record = codex::find_timeline_at(conn, &book_id, no)?;
                let item = json!({
                    "chapter": no,
                    "storyTime": record.as_ref().map(|row| row.story_time.clone()),
                    "events": record
                        .as_ref()
                        .and_then(|row| serde_json::from_str::<Value>(&row.events).ok())
                        .unwrap_or(Value::Null),
                    "outcome": record.as_ref().map(|row| row.outcome.clone()),
                });
                let mut probe = items.clone();
                probe.push(item.clone());
                if !fits(&json!({ "chapters": probe })) {
                    truncated = true;
                    break;
                }
                items.push(item);
            }
            let mut output = json!({ "chapters": items });
            if truncated {
                output["note"] = json!("还有更多章节，请缩小区间");
            }
            Ok(output.to_string())
        })
    }
}

// ---------- who_knows ----------

struct WhoKnowsTool {
    store: Arc<Store>,
}

impl AgentTool for WhoKnowsTool {
    fn name(&self) -> &str {
        "who_knows"
    }

    fn description(&self) -> &str {
        "查知情账：谁知道某条事实/关系/剧情线，或与某角色相关的知情记录。\
         入参 JSON：{\"book_id\":\"...\",\"target_id\":\"...\"}（查某条记录谁知道）\
         或 {\"book_id\":\"...\",\"entity_id\":\"...\"}（查该角色知道什么及关于 TA 的记录）。\
         知情功能未开启时会明确提示。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "target_id": {"type": "string", "description": "事实/关系/剧情线 id"},
                "entity_id": {"type": "string", "description": "角色实体 id"}
            },
            "required": ["book_id"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        let target_id = tool_opt_str(&value, "target_id");
        let entity_id = tool_opt_str(&value, "entity_id");
        if target_id.is_none() && entity_id.is_none() {
            return Err(AppError::Validation("需要 target_id 或 entity_id".to_string()));
        }
        self.store.with_conn(|conn| {
            if !codex_knowledge_enabled(conn, &book_id)? {
                return Ok("知情功能未开启".to_string());
            }
            let records = codex::list_knowledge(conn, &book_id)?;
            let mut rows = Vec::new();
            for record in &records {
                let matched = match &target_id {
                    Some(id) => record.target_id == *id,
                    None => match &entity_id {
                        Some(id) => {
                            record.knower_id == *id
                                || target_involves(conn, record, id)?
                        }
                        None => false,
                    },
                };
                if !matched {
                    continue;
                }
                rows.push(json!({
                    "who": codex::find_entity(conn, &record.knower_id)?
                        .map(|entity| entity.name)
                        .unwrap_or_else(|| record.knower_id.clone()),
                    "target": describe_target(conn, record)?,
                    "learnedChapter": chapter_no_or_null(conn, &record.learned_chapter_id),
                    "how": record.how,
                }));
            }
            Ok(json!({ "records": rows }).to_string())
        })
    }
}

fn tool_opt_str(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// 知情目标是否与实体相关：事实属于它 / 关系两端含它 / 剧情线当事人含它。
fn target_involves(
    conn: &Connection,
    record: &codex::KnowledgeRecord,
    entity_id: &str,
) -> AppResult<bool> {
    Ok(match record.target_type.as_str() {
        "fact" => codex::find_fact(conn, &record.target_id)?
            .and_then(|fact| fact.entity_id)
            .as_deref()
            == Some(entity_id),
        "relation" => codex::find_relation(conn, &record.target_id)?
            .map(|relation| relation.from_id == entity_id || relation.to_id == entity_id)
            .unwrap_or(false),
        "thread" => codex::find_thread(conn, &record.target_id)?
            .map(|thread| {
                let parties: Vec<String> = serde_json::from_str(&thread.parties).unwrap_or_default();
                parties.iter().any(|id| id == entity_id)
            })
            .unwrap_or(false),
        _ => false,
    })
}

/// 知情目标解析为可读文本。
fn describe_target(conn: &Connection, record: &codex::KnowledgeRecord) -> AppResult<String> {
    let entity_name = |id: &str| -> AppResult<String> {
        Ok(codex::find_entity(conn, id)?
            .map(|entity| entity.name)
            .unwrap_or_else(|| id.to_string()))
    };
    Ok(match record.target_type.as_str() {
        "fact" => codex::find_fact(conn, &record.target_id)?
            .map(|fact| format!("事实「{}」", fact.text))
            .unwrap_or_else(|| format!("事实 {}", record.target_id)),
        "relation" => match codex::find_relation(conn, &record.target_id)? {
            Some(relation) => format!(
                "{}与{}的关系「{}」",
                entity_name(&relation.from_id)?,
                entity_name(&relation.to_id)?,
                relation.relation
            ),
            None => format!("关系 {}", record.target_id),
        },
        "thread" => codex::find_thread(conn, &record.target_id)?
            .map(|thread| format!("剧情线「{}」", thread.title))
            .unwrap_or_else(|| format!("剧情线 {}", record.target_id)),
        _ => record.target_id.clone(),
    })
}

// ---------- 提案工具（载荷改造在 05 阶段） ----------

struct ProposeCodexTool {
    store: Arc<Store>,
}

impl AgentTool for ProposeCodexTool {
    fn name(&self) -> &str {
        "propose_codex"
    }

    fn description(&self) -> &str {
        "提交设定变更提案（新实体/新事实/状态推进/新建剧情线/剧情线推进/章摘要/时间线/关系变更/新事件等），\
         写入待确认队列，不直接修改设定。讨论模式下没有正在定稿的章节，不要求原文依据，但会经过校验与去重。\
         入参 JSON：{\"book_id\":\"...\",...提案字段}，字段一律 camelCase。\
         常用格式示例：\
         实体 {\"type\":\"entity\",\"category\":\"character\",\"name\":\"陈默\",\"aliases\":[\"老陈\"],\"summary\":\"一句话简介\"}，\
         summary 不超过 30 字，category 可选 character/faction/location/item/creature/concept；\
         事实 {\"type\":\"fact\",\"entityName\":\"陈默\",\"text\":\"惯用左手\",\"facet\":\"habit\",\"slot\":null,\"fromChapter\":1}，\
         text 不超过 80 字（rule 侧不超过 150 字），facet 可选 identity/appearance/habit/ability/travel/daily/detail/rule，slot 为同类替换分组；\
         状态 {\"type\":\"state\",\"entityName\":\"陈默\",\"key\":\"location\",\"value\":\"北境\",\"fromChapter\":3}，\
         key 可选 location/possession/role/goal/mood/health，同 key 旧状态会自动关闭；\
         剧情线 {\"type\":\"thread\",\"kind\":\"conflict\",\"title\":\"钥匙下落\",\"summary\":\"...\",\"parties\":[\"陈默\"],\"plantedChapter\":3}，\
         kind 可选 conflict/foreshadow/hook；\
         剧情线推进 {\"type\":\"thread_beat\",\"title\":\"钥匙下落\",\"chapter\":5,\"note\":\"一句话推进\"}，\
         title 必须是已有剧情线的原标题（先用 list_threads 查，不要自己概括一个标题），要开新剧情线用 thread；\
         条目 {\"type\":\"entry\",\"entityName\":\"陈默\",\"kind\":\"profile\",\"title\":\"身份\",\"content\":\"描述\",\"fromChapter\":12}；\
         条目过期 {\"type\":\"entry_close\",\"entityName\":\"陈默\",\"title\":\"身份\",\"toChapter\":11}；\
         关系 {\"type\":\"relation\",\"fromName\":\"A\",\"toName\":\"B\",\"relation\":\"师徒\",\"kind\":\"belonging\",\"fromChapter\":1}；\
         事件 {\"type\":\"event\",\"entityName\":\"A\",\"kind\":\"death\",\"title\":\"陨落\",\"detail\":\"经过\",\"chapterIndex\":1}。\
         章摘要（type=summary）的 summary 不超过 300 字。\
         预埋规则：只有时间线（timeline）可以为尚未创建的章节预埋；\
         章摘要（summary）、剧情线推进（thread_beat）、条目过期（entry_close）记录的是某一章里已经发生的事，\
         chapter / toChapter 必须是已经存在的章节，不要为还没写的章节提交这三类提案；\
         想提前安排后续剧情，改用 thread（新剧情线）或 timeline（预埋时间线）。\
         引用校验在提交时同步执行：entityName 必须是已有实体（含别名）或本轮已提交的实体提案；\
         thread_beat 的剧情线、thread_beat/summary 的章节、edit/delete 的目标必须已存在。\
         校验不通过会直接报错并说明缺什么，按报错提示用只读工具查现状、修正字段后重新提交，不要原样重试，也不要改让作者手动处理。\
         相同内容的提案会被自动去重，返回 duplicate 或 suppressed 时不要再次提交。\
         提交后发现内容有偏差，用 update_proposal 修改对应提案卡；作者不要这条提案时用 discard_proposal 撤回。"
    }

    fn parameters(&self) -> Value {
        proposal_tool_parameters()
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
            // 重复与屏蔽都不是错误：给模型明确回执，避免它把这当失败反复重试。
            InsertOutcome::Duplicate(existing) => json!({
                "ok": true,
                "duplicate": true,
                "proposal_id": existing,
                "message": "相同内容的提案已在待确认队列中，无需重复提交。"
            }),
            InsertOutcome::Suppressed => json!({
                "ok": true,
                "suppressed": true,
                "message": "作者已标记以后不要再提这类提案，请换别的内容。"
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
         name 定位实体，newName 改名，summary/aliases/category 只给要改的（summary 不超过 30 字）；\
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
            "required": ["book_id", "type"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        submit_proposal_call(&self.store, input)
    }
}

/// propose / update 两个提案工具共用的入参 schema（update 额外要求 proposal_id）。
fn proposal_tool_parameters() -> Value {
    json!({
        "type": "object",
        "properties": {
            "book_id": {"type": "string", "description": "书 id"},
            "type": {"type": "string", "description": "提案类型：entity/fact/state/thread/thread_beat/summary/timeline/entry/entry_close/relation/event"},
            "category": {"type": "string", "description": "entity 必填：character/faction/location/item/creature/concept"},
            "name": {"type": "string", "description": "entity：实体名称"},
            "aliases": {"type": "array", "items": {"type": "string"}, "description": "entity：别名列表"},
            "summary": {"type": "string", "description": "entity：一句话简介 / thread：剧情线概述"},
            "chapter": {"type": "integer", "description": "entity/state/thread_beat/summary/timeline：来源章号"},
            "entity_name": {"type": "string", "description": "fact/state/entry/event：所属实体名（entityName），必须是已有实体名或别名"},
            "text": {"type": "string", "description": "fact：事实文本"},
            "facet": {"type": "string", "description": "fact：事实侧面，见工具说明"},
            "slot": {"type": "string", "description": "fact：同类替换分组，可空"},
            "from_chapter": {"type": "integer", "description": "fact/state/entry/relation：起始生效章号（fromChapter）"},
            "key": {"type": "string", "description": "state：状态键（location/possession/role/goal/mood/health）"},
            "value": {"type": "string", "description": "state：状态值"},
            "kind": {"type": "string", "description": "thread/entry/relation/event 的类型枚举，见工具说明"},
            "title": {"type": "string", "description": "thread/thread_beat/entry/event：标题；thread_beat 时必须是 list_threads 查到的已有剧情线原标题"},
            "note": {"type": "string", "description": "thread_beat：一句话推进"},
            "parties": {"type": "array", "items": {"type": "string"}, "description": "thread：当事人实体名列表"},
            "planted_chapter": {"type": "integer", "description": "thread：埋设章号（plantedChapter）"},
            "content": {"type": "string", "description": "entry：条目内容"},
            "detail": {"type": "string", "description": "event：事件经过"},
            "from_name": {"type": "string", "description": "relation：起点实体名（fromName）"},
            "to_name": {"type": "string", "description": "relation：终点实体名（toName）"},
            "relation": {"type": "string", "description": "relation：关系描述（如 师徒）"},
            "to_chapter": {"type": "integer", "description": "entry_close：条目最后生效章号（toChapter，含）"},
            "chapter_index": {"type": "integer", "description": "event：事件发生的章号（chapterIndex）"},
            "story_time": {"type": "string", "description": "event/timeline：故事内时间（storyTime）"},
            "ending_mood": {"type": "string", "description": "summary：情绪落点（endingMood）"},
            "threads_touched": {"type": "array", "items": {"type": "string"}, "description": "summary：触及的剧情线标题（threadsTouched）"},
            "events": {"type": "array", "items": {"type": "string"}, "description": "timeline：事件列表"},
            "outcome": {"type": "string", "description": "timeline：不可逆变化"}
        },
        "required": ["book_id", "type"]
    })
}

// ---------- 提案卡管理（纠正 / 撤回已提交的提案） ----------

struct ListPendingProposalsTool {
    store: Arc<Store>,
}

impl AgentTool for ListPendingProposalsTool {
    fn name(&self) -> &str {
        "list_pending_proposals"
    }

    fn description(&self) -> &str {
        "列当前待确认的提案卡（按提交顺序，含提案 id 与一行摘要）。\
         作者用「第几条」「那张 XX 卡」指代提案时，先用本工具对上 proposal_id。\
         入参 JSON：{\"book_id\":\"...\"}。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"}
            },
            "required": ["book_id"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        self.store.with_conn(|conn| {
            let rows = list_pending_summaries(conn, &book_id)?;
            // 逐条累加，超预算即停并附提示。
            let mut items: Vec<Value> = Vec::new();
            let mut truncated = false;
            for row in rows {
                let item = json!({
                    "id": row.id,
                    "type": row.label,
                    "summary": row.summary,
                });
                let mut probe = items.clone();
                probe.push(item.clone());
                if !fits(&json!({ "proposals": probe })) {
                    truncated = true;
                    break;
                }
                items.push(item);
            }
            if items.is_empty() {
                return Ok("当前没有待确认的提案。".to_string());
            }
            let mut output = json!({ "proposals": items });
            if truncated {
                output["note"] = json!("提案较多已截断，请让作者先处理一部分再看剩余的");
            }
            Ok(output.to_string())
        })
    }
}

struct UpdateProposalTool {
    store: Arc<Store>,
}

impl AgentTool for UpdateProposalTool {
    fn name(&self) -> &str {
        "update_proposal"
    }

    fn description(&self) -> &str {
        "按 id 修改一张待确认的提案卡（作者纠正理解偏差时用）：\
         入参 = proposal_id + 修改后的完整提案字段（字段与 propose_codex 完全一致，给完整内容，不要只给差异）。\
         修改在原卡上生效，不需要作者确认修改本身，卡片仍在待确认队列等作者确认入库。\
         proposal_id 可用 list_pending_proposals 查询；只能改 pending 状态的卡。\
         入参 JSON：{\"book_id\":\"...\",\"proposal_id\":\"...\",\"evidence\":\"依据\",...提案字段}。\
         修改后的内容与另一张待确认卡重复时返回 duplicate，本卡未改动，\
         此时用 discard_proposal 撤掉其中一张即可。"
    }

    fn parameters(&self) -> Value {
        let mut schema = proposal_tool_parameters();
        schema["properties"]["proposal_id"] =
            json!({"type": "string", "description": "要修改的提案 id"});
        schema["required"] = json!(["book_id", "proposal_id", "type"]);
        schema
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        let proposal_id = tool_str(&value, "proposal_id")?;
        let evidence = value
            .get("evidence")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let payload: CodexProposalPayload = serde_json::from_value(value.clone())
            .map_err(|error| AppError::Validation(format!("提案格式不合法：{error}")))?;
        let output = self.store.with_conn(|conn| {
            Ok(match update_proposal_record(conn, &book_id, &proposal_id, &payload, &evidence)? {
                UpdateOutcome::Updated(record) => json!({
                    "ok": true,
                    "proposal_id": record.id,
                    "message": "提案卡已按新内容更新，等待作者确认入库。",
                }),
                UpdateOutcome::Duplicate(existing) => json!({
                    "ok": false,
                    "duplicate": true,
                    "proposal_id": existing,
                    "message": "修改后的内容与另一张待确认提案重复，本卡未改动；\
                     可用 discard_proposal 撤掉其中一张。"
                }),
                UpdateOutcome::Suppressed => json!({
                    "ok": true,
                    "suppressed": true,
                    "message": "修改后的内容命中作者的屏蔽名单，该提案卡已自动丢弃，请换别的内容。"
                }),
            })
        })?;
        Ok(output.to_string())
    }
}

struct DiscardProposalTool {
    store: Arc<Store>,
}

impl AgentTool for DiscardProposalTool {
    fn name(&self) -> &str {
        "discard_proposal"
    }

    fn description(&self) -> &str {
        "撤回一张待确认的提案卡（作者不要这条提案、或整张卡方向都错了时用）：\
         按 proposal_id 丢弃，卡片从待确认队列移除，不需要作者确认。\
         proposal_id 可用 list_pending_proposals 查询；只能撤 pending 状态的卡。\
         注意区分：edit_codex / delete_codex 是对正式设定提交修改/删除提案，\
         本工具只撤提案卡本身，不动任何设定。\
         入参 JSON：{\"book_id\":\"...\",\"proposal_id\":\"...\"}。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "book_id": {"type": "string", "description": "书 id"},
                "proposal_id": {"type": "string", "description": "要撤回的提案 id"}
            },
            "required": ["book_id", "proposal_id"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = tool_input(input)?;
        let book_id = tool_book(&value)?.to_string();
        let proposal_id = tool_str(&value, "proposal_id")?;
        self.store.with_conn(|conn| {
            discard_proposal_record(conn, &book_id, &proposal_id)?;
            Ok(json!({ "ok": true, "message": "提案卡已撤回。" }).to_string())
        })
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
            "required": ["book_id", "type"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        submit_proposal_call(&self.store, input)
    }
}
