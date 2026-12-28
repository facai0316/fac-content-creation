//! 写入端校验：手工保存与提案确认共用，全部在 store 写入口内部执行。

use rusqlite::{params, Connection};

use super::fact::FactRecord;
use crate::shared::error::{AppError, AppResult};

pub const MAX_ENTITY_SUMMARY: usize = 100;
pub const MAX_FACT_TEXT: usize = 200;
pub const MAX_RULE_TEXT: usize = 400;
pub const MAX_CHAPTER_SUMMARY: usize = 800;
pub const MAX_STYLE_SAMPLE_TEXT: usize = 800;
pub const MAX_PINNED_FACTS: usize = 6;

fn char_len(value: &str) -> usize {
    value.trim().chars().count()
}

fn ensure_max(field: &str, value: &str, max: usize) -> AppResult<()> {
    if char_len(value) > max {
        return Err(AppError::Validation(format!(
            "{field}不能超过 {max} 字（当前 {} 字）",
            char_len(value)
        )));
    }
    Ok(())
}

pub fn validate_enum(value: &str, allowed: &[&str], field: &str) -> AppResult<()> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(AppError::Validation(format!(
            "{field}不合法：{value}，可选值：{}",
            allowed.join("、")
        )))
    }
}

/// 实体简介不超过 100 字。
pub fn validate_entity_summary(summary: &str) -> AppResult<()> {
    ensure_max("实体简介", summary, MAX_ENTITY_SUMMARY)
}

/// 事实内容：普通事实不超过 200 字，规则类（facet = rule）不超过 400 字。
pub fn validate_fact_text(facet: &str, text: &str) -> AppResult<()> {
    let max = if facet == "rule" { MAX_RULE_TEXT } else { MAX_FACT_TEXT };
    ensure_max("事实内容", text, max)
}

/// 章摘要不超过 800 字。
pub fn validate_chapter_summary(summary: &str) -> AppResult<()> {
    ensure_max("章摘要", summary, MAX_CHAPTER_SUMMARY)
}

/// 样章文本不超过 800 字。
pub fn validate_style_sample_text(text: &str) -> AppResult<()> {
    ensure_max("样章文本", text, MAX_STYLE_SAMPLE_TEXT)
}

/// 别名非空。
pub fn validate_alias(alias: &str) -> AppResult<()> {
    if alias.trim().is_empty() {
        return Err(AppError::Validation("别名不能为空".to_string()));
    }
    Ok(())
}

/// 钉住的事实每本书最多 6 条；exclude_id 用于更新时排除自身。
pub fn ensure_pinned_fact_slot(
    conn: &Connection,
    book_id: &str,
    exclude_id: Option<&str>,
) -> AppResult<()> {
    let count: i64 = match exclude_id {
        Some(id) => conn.query_row(
            "SELECT COUNT(*) FROM codex_fact WHERE book_id = ?1 AND is_pinned = 1 AND id != ?2",
            params![book_id, id],
            |row| row.get(0),
        )?,
        None => conn.query_row(
            "SELECT COUNT(*) FROM codex_fact WHERE book_id = ?1 AND is_pinned = 1",
            params![book_id],
            |row| row.get(0),
        )?,
    };
    if count >= MAX_PINNED_FACTS as i64 {
        return Err(AppError::Validation(format!(
            "每本书最多钉住 {MAX_PINNED_FACTS} 条事实，请先取消其他钉住"
        )));
    }
    Ok(())
}

/// 事实记录写入口校验：facet 枚举 + 文本长度。
pub fn validate_fact(record: &FactRecord) -> AppResult<()> {
    validate_enum(&record.facet, super::FACT_FACETS, "事实侧面")?;
    validate_fact_text(&record.facet, &record.text)
}
