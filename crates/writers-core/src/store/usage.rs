//! usage_log 表：记录每次生成调用的模型、估算 token 与时间。

use rusqlite::{params, Connection};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct UsageRecord {
    pub id: String,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub model_name: String,
    pub book_id: Option<String>,
    pub chapter_id: Option<String>,
    pub action: String,
    pub status: String,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub created_at: String,
}

const COLUMNS: &str = "id, provider_id, model_id, model_name, book_id, chapter_id, action, status, prompt_tokens, completion_tokens, total_tokens, created_at";

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<UsageRecord> {
    Ok(UsageRecord {
        id: row.get(0)?,
        provider_id: row.get(1)?,
        model_id: row.get(2)?,
        model_name: row.get(3)?,
        book_id: row.get(4)?,
        chapter_id: row.get(5)?,
        action: row.get(6)?,
        status: row.get(7)?,
        prompt_tokens: row.get(8)?,
        completion_tokens: row.get(9)?,
        total_tokens: row.get(10)?,
        created_at: row.get(11)?,
    })
}

pub fn insert(conn: &Connection, record: &UsageRecord) -> AppResult<()> {
    conn.execute(
        "INSERT INTO usage_log
            (id, provider_id, model_id, model_name, book_id, chapter_id, action, status,
             prompt_tokens, completion_tokens, total_tokens, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            record.id,
            record.provider_id,
            record.model_id,
            record.model_name,
            record.book_id,
            record.chapter_id,
            record.action,
            record.status,
            record.prompt_tokens,
            record.completion_tokens,
            record.total_tokens,
            record.created_at
        ],
    )?;
    Ok(())
}

pub fn list_recent(conn: &Connection, limit: usize) -> AppResult<Vec<UsageRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM usage_log ORDER BY created_at DESC, id DESC LIMIT ?1"
    ))?;
    let rows = stmt
        .query_map(params![limit as i64], map_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn count(conn: &Connection) -> AppResult<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM usage_log", [], |row| row.get(0))?)
}
