//! codex_thread：剧情线账（conflict / foreshadow / hook）。
//! due_chapter_id 是唯一排期字段；没有到期章的线只做「长期未推进」提示。

use rusqlite::{params, Connection, OptionalExtension};

use super::validate;
use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct ThreadRecord {
    pub id: String,
    pub book_id: String,
    pub kind: String,
    pub title: String,
    pub summary: String,
    /// JSON 数组，实体 id。
    pub parties: String,
    pub planted_chapter_id: Option<String>,
    pub due_chapter_id: Option<String>,
    pub status: String,
    pub last_beat_chapter_id: Option<String>,
    pub delivered_chapter_id: Option<String>,
    /// JSON 数组，每项含章 id 与一句话。
    pub beats: String,
    pub created_at: String,
    pub updated_at: String,
}

const THREAD_COLS: &str = "id, book_id, kind, title, summary, parties, planted_chapter_id, due_chapter_id, status, last_beat_chapter_id, delivered_chapter_id, beats, created_at, updated_at";

fn map_thread(row: &rusqlite::Row<'_>) -> rusqlite::Result<ThreadRecord> {
    Ok(ThreadRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        kind: row.get(2)?,
        title: row.get(3)?,
        summary: row.get(4)?,
        parties: row.get(5)?,
        planted_chapter_id: row.get(6)?,
        due_chapter_id: row.get(7)?,
        status: row.get(8)?,
        last_beat_chapter_id: row.get(9)?,
        delivered_chapter_id: row.get(10)?,
        beats: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

pub fn list_threads(conn: &Connection, book_id: &str) -> AppResult<Vec<ThreadRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {THREAD_COLS} FROM codex_thread WHERE book_id = ?1 ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_thread)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_threads_by_status(
    conn: &Connection,
    book_id: &str,
    status: &str,
) -> AppResult<Vec<ThreadRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {THREAD_COLS} FROM codex_thread WHERE book_id = ?1 AND status = ?2
          ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id, status], map_thread)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_thread(conn: &Connection, id: &str) -> AppResult<Option<ThreadRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {THREAD_COLS} FROM codex_thread WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_thread).optional()?)
}

pub fn insert_thread(conn: &Connection, record: &ThreadRecord) -> AppResult<()> {
    validate::validate_enum(&record.kind, super::THREAD_KINDS, "剧情线类型")?;
    validate::validate_enum(&record.status, super::THREAD_STATUSES, "剧情线状态")?;
    conn.execute(
        &format!(
            "INSERT INTO codex_thread ({THREAD_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
        ),
        params![
            record.id,
            record.book_id,
            record.kind,
            record.title,
            record.summary,
            record.parties,
            record.planted_chapter_id,
            record.due_chapter_id,
            record.status,
            record.last_beat_chapter_id,
            record.delivered_chapter_id,
            record.beats,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_thread(conn: &Connection, record: &ThreadRecord) -> AppResult<()> {
    validate::validate_enum(&record.kind, super::THREAD_KINDS, "剧情线类型")?;
    validate::validate_enum(&record.status, super::THREAD_STATUSES, "剧情线状态")?;
    conn.execute(
        "UPDATE codex_thread SET kind = ?2, title = ?3, summary = ?4, parties = ?5,
            planted_chapter_id = ?6, due_chapter_id = ?7, status = ?8,
            last_beat_chapter_id = ?9, delivered_chapter_id = ?10, beats = ?11, updated_at = ?12
          WHERE id = ?1",
        params![
            record.id,
            record.kind,
            record.title,
            record.summary,
            record.parties,
            record.planted_chapter_id,
            record.due_chapter_id,
            record.status,
            record.last_beat_chapter_id,
            record.delivered_chapter_id,
            record.beats,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_thread(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_thread WHERE id = ?1", params![id])?)
}

/// 删除实体时摘除 parties 里的 JSON 引用。
pub fn remove_entity_refs(conn: &Connection, book_id: &str, entity_id: &str) -> AppResult<()> {
    for record in list_threads(conn, book_id)? {
        let parties: Vec<String> = serde_json::from_str(&record.parties).unwrap_or_default();
        if !parties.iter().any(|party| party == entity_id) {
            continue;
        }
        let filtered: Vec<&String> = parties.iter().filter(|party| *party != entity_id).collect();
        conn.execute(
            "UPDATE codex_thread SET parties = ?2, updated_at = ?3 WHERE id = ?1",
            params![
                record.id,
                serde_json::to_string(&filtered).unwrap_or_else(|_| "[]".to_string()),
                record.updated_at
            ],
        )?;
    }
    Ok(())
}
