//! 代码检查（ADR 0007 第一道审核）与模型审核（第二道审核，Discuss 槽位）。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::commands::codex::writeback::verify_evidence;
use crate::llm::{ChatRequest, ModelGateway};
use crate::shared::error::{AppError, AppResult};
use crate::store::codex;

/// 一条审核问题。kind：misattrib（张冠李戴/出场人越界）、logic、purple
/// （不合时宜的金句/禁用句式）、drift（剧情发散）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewIssue {
    #[serde(rename = "type")]
    pub kind: String,
    pub quote: String,
    pub reason: String,
    pub suggestion: String,
}

/// 对当前拍草稿跑代码检查。两条规则都以「名字或别名整体出现」为命中口径。
pub fn code_checks(
    conn: &Connection,
    book_id: &str,
    beat: &super::context::BeatView,
    draft: &str,
) -> AppResult<Vec<ReviewIssue>> {
    let mut issues = Vec::new();

    // 出场人：active 实体的名字或别名出现在草稿里，但不在本拍 cast 里。
    let entities = codex::list_entities(conn, book_id)?;
    let aliases = codex::list_aliases(conn, book_id)?;
    for entity in entities
        .iter()
        .filter(|entity| entity.status == "active")
    {
        if beat.cast_ids.iter().any(|id| id == &entity.id) {
            continue;
        }
        let mut hit: Option<String> = None;
        if draft.contains(entity.name.trim()) && !entity.name.trim().is_empty() {
            hit = Some(entity.name.trim().to_string());
        } else {
            let aliases_of_entity: Vec<String> = aliases
                .iter()
                .filter(|alias| alias.entity_id == entity.id)
                .map(|alias| alias.alias.trim().to_string())
                .collect();
            for alias in aliases_of_entity {
                if !alias.is_empty() && draft.contains(&alias) {
                    hit = Some(alias);
                    break;
                }
            }
        }
        if let Some(quote) = hit {
            issues.push(ReviewIssue {
                kind: "misattrib".to_string(),
                quote,
                reason: format!("{}不在本拍出场人物里", entity.name),
                suggestion: format!(
                    "删掉或改写涉及「{}」的句子；如确需出场，把该角色加入本拍出场人物并更新梗概",
                    entity.name
                ),
            });
        }
    }

    // 禁用句式：文风档案的 banned_words 逐项在草稿里出现即命中。
    let banned = crate::codex::style::conn_style_parts(conn, book_id)?.banned_words;
    for item in banned {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        if draft.contains(item) {
            issues.push(ReviewIssue {
                kind: "purple".to_string(),
                quote: item.to_string(),
                reason: "出现禁用句式".to_string(),
                suggestion: format!("改写或删掉「{item}」处的表述"),
            });
        }
    }
    Ok(issues)
}

// ---------- 模型审核（ADR 0007 第二道审核） ----------

/// 合法的问题类型；模型给出这四个之外的值时按 logic 处理。
const VALID_KINDS: [&str; 4] = ["misattrib", "logic", "purple", "drift"];

/// 模型审核的返回。相比计划签名的差异：`dropped` 单列——quote 不在草稿里
/// 逐字出现的问题条目被丢弃，条数要记进日志的 review 条目，二元组装不下。
#[derive(Debug, Clone)]
pub struct ModelReviewOutcome {
    pub passed: bool,
    pub issues: Vec<ReviewIssue>,
    pub dropped: usize,
}

/// 模型审核：调一次 discuss 槽位（模型与温度由调用方装进 request），解析
/// JSON 结果并校验。`verdict` 为 fail 但有效问题被全部丢弃时按通过处理。
/// quote 必须在 `draft` 里逐字出现且不少于 8 个字（口径与 verify_evidence
/// 一致），不满足的条目丢弃。走流式网关：`on_reasoning` 透传思考增量
/// （审核可长数分钟，外发以免界面静默），正文增量不外发（结果是 JSON）。
pub fn model_review(
    gateway: &dyn ModelGateway,
    request: &ChatRequest,
    draft: &str,
    on_reasoning: &mut dyn FnMut(&str),
) -> AppResult<ModelReviewOutcome> {
    let response = gateway.chat_stream(
        request.clone(),
        &mut |_| true,
        on_reasoning,
        &mut |_, _, _| {},
    )?;
    let value = super::outlines::extract_json(&response.content)
        .map_err(|_| AppError::Internal("审核结果不是合法的 JSON".to_string()))?;
    let verdict_fail = value.get("verdict").and_then(Value::as_str) == Some("fail");
    let mut issues = Vec::new();
    let mut dropped = 0usize;
    if let Some(raw) = value.get("issues").and_then(Value::as_array) {
        for item in raw {
            let kind = match item.get("type").and_then(Value::as_str).unwrap_or("logic") {
                known if VALID_KINDS.contains(&known) => known.to_string(),
                _ => "logic".to_string(),
            };
            let quote = item
                .get("quote")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let reason = item
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let suggestion = item
                .get("suggestion")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if verify_evidence(&quote, draft) {
                issues.push(ReviewIssue {
                    kind,
                    quote,
                    reason,
                    suggestion,
                });
            } else {
                dropped += 1;
            }
        }
    }
    // fail 但丢弃后没有剩余条目：按通过处理。
    let passed = !verdict_fail || issues.is_empty();
    Ok(ModelReviewOutcome {
        passed,
        issues,
        dropped,
    })
}
