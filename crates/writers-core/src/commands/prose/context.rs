//! 正文流水线的上下文装配（ADR 0007）：卡快照与出文提示词的各分块。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::commands::codex::options::codex_knowledge_enabled;
use crate::shared::error::{AppError, AppResult};
use crate::store::{chapter, codex};

/// 人物卡整体预算（字符数），超出按实体顺序截断。
const CARD_BODY_LIMIT: usize = 3_000;

/// 快照里的节拍：cast 是实体名（提示词直接可用），cast_ids 供装配与审核用。
/// 字段带默认值：旧快照缺字段时按空值兼容，不做整卡丢弃。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BeatView {
    #[serde(default)]
    pub cast: Vec<String>,
    #[serde(default)]
    pub cast_ids: Vec<String>,
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub obstacle: String,
    #[serde(default)]
    pub entry_state: String,
    #[serde(default)]
    pub exit_state: String,
}

/// 启动运行时把作战卡渲染成的快照，运行期间不受改卡影响。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardSnapshot {
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub ending_mood: String,
    #[serde(default)]
    pub constraints: Vec<String>,
    /// 剧情线标题。
    #[serde(default)]
    pub threads: Vec<String>,
    /// 作者补充：启动运行时输入框里的文字，可为空。
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub beats: Vec<BeatView>,
}

impl CardSnapshot {
    pub fn parse(raw: &str) -> Self {
        serde_json::from_str(raw).unwrap_or(CardSnapshot {
            goal: String::new(),
            ending_mood: String::new(),
            constraints: Vec::new(),
            threads: Vec::new(),
            note: String::new(),
            beats: Vec::new(),
        })
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }
}

/// 按当前作战卡生成快照。id 换名字：实体用 find_entity，剧情线按 id 取标题；
/// 查不到的 id 跳过。卡不存在时返回空快照（note 保留）。
pub fn snapshot_card(conn: &Connection, chapter_id: &str, note: &str) -> AppResult<CardSnapshot> {
    let Some(plan) = codex::find_chapter_plan(conn, chapter_id)? else {
        return Ok(CardSnapshot {
            goal: String::new(),
            ending_mood: String::new(),
            constraints: Vec::new(),
            threads: Vec::new(),
            note: note.to_string(),
            beats: Vec::new(),
        });
    };
    let thread_ids: Vec<String> = serde_json::from_str(&plan.threads).unwrap_or_default();
    let mut threads = Vec::new();
    for id in thread_ids {
        if let Some(thread) = codex::find_thread(conn, &id)? {
            threads.push(thread.title);
        }
    }
    let mut beats = Vec::new();
    for beat in codex::parse_beats(&plan.beats) {
        let mut cast = Vec::new();
        let mut cast_ids = Vec::new();
        for id in beat.cast {
            if let Some(entity) = codex::find_entity(conn, &id)? {
                cast.push(entity.name);
                cast_ids.push(entity.id);
            }
        }
        beats.push(BeatView {
            cast,
            cast_ids,
            goal: beat.goal,
            obstacle: beat.obstacle,
            entry_state: beat.entry_state,
            exit_state: beat.exit_state,
        });
    }
    Ok(CardSnapshot {
        goal: plan.goal,
        ending_mood: plan.ending_mood,
        constraints: codex::parse_constraints(&plan.constraints),
        threads,
        note: note.to_string(),
        beats,
    })
}

/// 装配出文的用户消息。各块顺序固定（见 03 计划任务 4）；`choice` 是当前拍
/// 最近一条 choice 日志的 payload（含 summary 与可选 supplement）。
#[allow(clippy::too_many_arguments)]
pub fn assemble_beat_context(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
    snapshot: &CardSnapshot,
    beat: usize,
    latest_sample: Option<&str>,
    choice: &serde_json::Value,
    feedback: Option<&str>,
) -> AppResult<String> {
    let Some(view) = snapshot.beats.get(beat) else {
        return Err(AppError::Internal(format!("节拍 {beat} 不在作战卡里")));
    };
    let chapter = chapter::find(conn, chapter_id)?.ok_or_else(|| AppError::NotFound("章节".to_string()))?;

    let mut text = String::new();
    // 1. 本章目标。
    text.push_str(&format!(
        "【本章目标】{}",
        snapshot.goal.trim()
    ));
    let mood = snapshot.ending_mood.trim();
    if !mood.is_empty() {
        text.push_str(&format!("（情绪落点：{mood}）"));
    }
    text.push('\n');
    // 2. 本章禁令。
    text.push_str("【本章禁令】\n");
    if snapshot.constraints.is_empty() {
        text.push_str("无\n");
    } else {
        for item in &snapshot.constraints {
            text.push_str(&format!("· {item}\n"));
        }
    }
    // 3. 本章推进的剧情线。
    text.push_str("【本章推进的剧情线】\n");
    if snapshot.threads.is_empty() {
        text.push_str("无\n");
    } else {
        for title in &snapshot.threads {
            text.push_str(&format!("· {title}\n"));
        }
    }
    // 4. 作者补充。
    let note = snapshot.note.trim();
    if !note.is_empty() {
        text.push_str(&format!("【作者补充】{note}\n"));
    }
    // 5. 本节拍。
    text.push_str(&format!(
        "【本节拍】第 {} 拍（共 {} 拍）\n目标：{}\n阻碍：{}\n入场状态：{}\n离场状态：{}\n出场人物：{}\n",
        beat + 1,
        snapshot.beats.len(),
        view.goal.trim(),
        view.obstacle.trim(),
        view.entry_state.trim(),
        view.exit_state.trim(),
        if view.cast.is_empty() { "无".to_string() } else { view.cast.join("、") },
    ));
    // 6. 本场人物卡。
    text.push_str("【本场人物卡】\n");
    text.push_str(&render_cast_card(conn, book_id, chapter_id, view)?);
    // 7. 正文尾部。
    text.push_str(&format!(
        "【正文尾部】\n{}\n",
        crate::agent::tail_slice(&chapter.content, crate::agent::TAIL_CHARS)
    ));
    // 8. 文风参考：有打样先给模仿指令再放打样；之后是现有文风段。
    text.push_str("【文风参考】\n");
    let sample = latest_sample.map(str::trim).filter(|text| !text.is_empty());
    if let Some(sample) = sample {
        text.push_str(&format!(
            "以下是作者亲笔的打样，模仿它的用词、句长和语气：\n{sample}\n"
        ));
    }
    let entities = codex::list_entities(conn, book_id)?;
    let name_of = |id: &str| -> Option<String> {
        entities
            .iter()
            .find(|entity| entity.id == id)
            .map(|entity| entity.name.clone())
    };
    let style = crate::codex::load_style_conn(conn, book_id, &view.cast_ids, name_of)?;
    let style = style.trim();
    if !style.is_empty() {
        text.push_str(style);
        text.push('\n');
    }
    // 9. 禁用句式。
    let banned = crate::codex::style::conn_style_parts(conn, book_id)?.banned_words;
    let banned: Vec<&str> = banned
        .iter()
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .collect();
    if !banned.is_empty() {
        text.push_str("【禁用句式】\n");
        for item in banned {
            text.push_str(&format!("· {item}\n"));
        }
    }
    // 10. 所选梗概。
    text.push_str("【所选梗概】\n");
    let summary = choice
        .get("summary")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .trim();
    text.push_str(&format!("{summary}\n"));
    if let Some(supplement) = choice
        .get("supplement")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        text.push_str(&format!("补充说明：{supplement}\n"));
    }
    // 11. 修改意见。
    if let Some(feedback) = feedback.map(str::trim).filter(|text| !text.is_empty()) {
        text.push_str(&format!("【修改意见】{feedback}\n"));
    }
    Ok(text)
}

/// 渲染本场人物卡：每个实体一块，整体超过预算时按实体顺序截断。
fn render_cast_card(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
    view: &BeatView,
) -> AppResult<String> {
    let states = codex::list_states_valid_at(conn, book_id, chapter_id)?;
    let facts = codex::list_facts_valid_at(conn, book_id, chapter_id)?;
    let knowledge_on = codex_knowledge_enabled(conn, book_id)?;

    let mut body = String::new();
    let mut used = 0usize;
    for (index, id) in view.cast_ids.iter().enumerate() {
        let Some(entity) = codex::find_entity(conn, id)? else {
            continue;
        };
        let mut block = format!("■ {}", entity.name);
        let summary = entity.summary.trim();
        if !summary.is_empty() {
            block.push_str(&format!("：{summary}"));
        }
        block.push('\n');
        let entity_states: Vec<String> = states
            .iter()
            .filter(|state| state.entity_id == *id)
            .map(|state| format!("{}={}", state.key, state.value))
            .collect();
        if !entity_states.is_empty() {
            block.push_str(&format!("  状态：{}\n", entity_states.join("；")));
        }
        let entity_facts: Vec<String> = facts
            .iter()
            .filter(|fact| fact.entity_id.as_deref() == Some(id.as_str()))
            .take(6)
            .map(|fact| fact.text.trim().to_string())
            .filter(|text| !text.is_empty())
            .collect();
        if !entity_facts.is_empty() {
            block.push_str(&format!("  事实：{}\n", entity_facts.join("；")));
        }
        if knowledge_on {
            let known = known_targets(conn, chapter_id, id)?;
            if !known.is_empty() {
                block.push_str("  已知：\n");
                for item in known {
                    block.push_str(&format!("  · {item}\n"));
                }
            }
        }
        let _ = index;
        let block_chars = block.chars().count();
        if used >= CARD_BODY_LIMIT {
            body.push_str("（人物卡已截断）\n");
            break;
        }
        if used + block_chars <= CARD_BODY_LIMIT {
            body.push_str(&block);
            used += block_chars;
        } else {
            let remaining = CARD_BODY_LIMIT - used;
            let cut = block
                .char_indices()
                .nth(remaining)
                .map(|(offset, _)| offset)
                .unwrap_or(block.len());
            body.push_str(&block[..cut]);
            body.push_str("（人物卡已截断）\n");
            break;
        }
    }
    Ok(body)
}

/// 该实体在当前章之前已经知道的目标描述（知情开关开启时才调用）。
fn known_targets(
    conn: &Connection,
    chapter_id: &str,
    knower_id: &str,
) -> AppResult<Vec<String>> {
    let order = codex::chapter_order(conn, chapter_id)?;
    let mut items = Vec::new();
    for record in codex::list_knowledge_by_knower(conn, knower_id)? {
        let learned_in_time = match &record.learned_chapter_id {
            None => true,
            Some(id) => codex::chapter_order(conn, id)? <= order,
        };
        if !learned_in_time {
            continue;
        }
        let described = match record.target_type.as_str() {
            "fact" => codex::find_fact(conn, &record.target_id)?
                .map(|fact| format!("事实「{}」", fact.text)),
            "relation" => codex::find_relation(conn, &record.target_id)?
                .map(|relation| {
                    let name = |entity_id: &str| -> String {
                        codex::find_entity(conn, entity_id)
                            .ok()
                            .flatten()
                            .map(|entity| entity.name)
                            .unwrap_or_else(|| entity_id.to_string())
                    };
                    format!(
                        "{}与{}的关系「{}」",
                        name(&relation.from_id),
                        name(&relation.to_id),
                        relation.relation
                    )
                }),
            "thread" => codex::find_thread(conn, &record.target_id)?
                .map(|thread| format!("剧情线「{}」", thread.title)),
            _ => None,
        };
        if let Some(item) = described {
            items.push(item);
        }
    }
    Ok(items)
}
