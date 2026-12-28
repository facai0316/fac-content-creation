//! 文风段渲染（06 阶段）：禁用词、必守写法、本章出场人物口吻与样章。
//!
//! 装配规则：样章每书最多 1 段启用（命令层保证），启用即注入；人物口吻
//! 只列本章出场人物；整段预算 `BUDGET_STYLE`，超预算先去样章，再去人物
//! 口吻，禁用词与必守写法不压缩。没有候选池、场景分类与自动检测。

use rusqlite::Connection;

use super::budget::BUDGET_STYLE;
use crate::llm::estimate_tokens;
use crate::shared::dto::CodexCharacterVoice;
use crate::shared::error::AppResult;
use crate::store::codex;

/// 文风档案的解析结果（JSON 字段解析失败的项按空处理）。
#[derive(Debug, Clone, Default)]
pub struct StyleParts {
    pub banned_words: Vec<String>,
    pub must_keep: Vec<String>,
    pub character_voice: Vec<CodexCharacterVoice>,
}

/// 渲染文风段正文（不含 `[文风]` 头，由 render_system / react 装配补上）。
/// `cast_ids` 是本章出场实体 id；`name_of` 把实体 id 解析为名字。
pub fn render_style_body(
    parts: &StyleParts,
    sample: Option<&str>,
    cast_ids: &[String],
    name_of: impl Fn(&str) -> Option<String>,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    let banned = joined(&parts.banned_words);
    if !banned.is_empty() {
        lines.push(format!("禁用词：{banned}"));
    }
    let must_keep = joined(&parts.must_keep);
    if !must_keep.is_empty() {
        lines.push(format!("必须保持的写法：{must_keep}"));
    }

    // 人物口吻：只列本章出场人物（按 entity_id 匹配）。
    let voice_lines: Vec<String> = parts
        .character_voice
        .iter()
        .filter_map(|voice| {
            let id = voice.entity_id.as_deref()?;
            if !cast_ids.iter().any(|cast| cast == id) {
                return None;
            }
            let name = name_of(id)?;
            let mut line = format!("{name}——{}", voice.style.trim());
            let catchphrase = voice.catchphrase.trim();
            if !catchphrase.is_empty() {
                line.push_str(&format!("，口头禅「{catchphrase}」"));
            }
            Some(line)
        })
        .collect();

    // 预算：2,000 token。超预算先去样章，再去人物口吻；禁用词与必守写法不压缩。
    let sample = sample.map(str::trim).filter(|text| !text.is_empty());
    let mut body = compose(&lines, &voice_lines, sample);
    if estimate_tokens(&body) > BUDGET_STYLE && sample.is_some() {
        body = compose(&lines, &voice_lines, None);
    }
    if estimate_tokens(&body) > BUDGET_STYLE && !voice_lines.is_empty() {
        body = compose(&lines, &[], None);
    }
    body
}

/// 文风段（含 `[文风]` 头）的 token 估算口径。
pub fn style_tokens(body: &str) -> usize {
    if body.trim().is_empty() {
        return 0;
    }
    estimate_tokens(&format!("[文风]\n{body}"))
}

fn compose(banned_keep: &[String], voice_lines: &[String], sample: Option<&str>) -> String {
    let mut lines = banned_keep.to_vec();
    lines.extend(voice_lines.iter().cloned());
    if let Some(sample) = sample {
        lines.push("样例：".to_string());
        lines.push(sample.to_string());
        lines.push(
            "注意：样例只用于把握句式、节奏与语气。样例里的人物、地名、事件、比喻对象一律不得沿用。"
                .to_string(),
        );
    }
    lines.join("\n")
}

fn joined(values: &[String]) -> String {
    values
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join("、")
}

/// 从库里装本书的文风段：档案 + 启用中的样章。返回正文（可能为空）。
pub fn load_style_conn(
    conn: &Connection,
    book_id: &str,
    cast_ids: &[String],
    name_of: impl Fn(&str) -> Option<String>,
) -> AppResult<String> {
    let parts = conn_style_parts(conn, book_id)?;
    let sample = codex::list_style_samples(conn, book_id)?
        .into_iter()
        .find(|sample| sample.active)
        .map(|sample| sample.text);
    Ok(render_style_body(&parts, sample.as_deref(), cast_ids, name_of))
}

pub fn conn_style_parts(conn: &Connection, book_id: &str) -> AppResult<StyleParts> {
    let Some(record) = codex::find_style_profile(conn, book_id)? else {
        return Ok(StyleParts::default());
    };
    Ok(StyleParts {
        banned_words: serde_json::from_str(&record.banned_words).unwrap_or_default(),
        must_keep: serde_json::from_str(&record.must_keep).unwrap_or_default(),
        character_voice: serde_json::from_str(&record.character_voice).unwrap_or_default(),
    })
}
