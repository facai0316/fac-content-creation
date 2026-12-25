//! codex_timeline：时间线账，每章一行（chapter_id 主键），events 为 JSON 数组。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct TimelineRecord {
    pub chapter_id: String,
    pub book_id: String,
    pub story_time: String,
    /// JSON 数组。
    pub events: String,
    pub outcome: String,
    pub updated_at: String,
}

const TIMELINE_COLS: &str = "chapter_id, book_id, story_time, events, outcome, updated_at";

fn map_timeline(row: &rusqlite::Row<'_>) -> rusqlite::Result<TimelineRecord> {
    Ok(TimelineRecord {
        chapter_id: row.get(0)?,
        book_id: row.get(1)?,
        story_time: row.get(2)?,
        events: row.get(3)?,
        outcome: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

/// 全书时间线，按章节顺序排列。
pub fn list_timelines(conn: &Connection, book_id: &str) -> AppResult<Vec<TimelineRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {0} FROM codex_timeline t
          JOIN chapter c ON c.id = t.chapter_id
         WHERE t.book_id = ?1 ORDER BY c.order_index ASC",
        TIMELINE_COLS
            .split(", ")
            .map(|col| format!("t.{col}"))
            .collect::<Vec<_>>()
            .join(", ")
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_timeline)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_timeline(conn: &Connection, chapter_id: &str) -> AppResult<Option<TimelineRecord>> {
    let mut stmt =
        conn.prepare(&format!("SELECT {TIMELINE_COLS} FROM codex_timeline WHERE chapter_id = ?1"))?;
    Ok(stmt.query_row(params![chapter_id], map_timeline).optional()?)
}

pub fn insert_timeline(conn: &Connection, record: &TimelineRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_timeline ({TIMELINE_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
        ),
        params![
            record.chapter_id,
            record.book_id,
            record.story_time,
            record.events,
            record.outcome,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_timeline(conn: &Connection, record: &TimelineRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_timeline SET story_time = ?2, events = ?3, outcome = ?4, updated_at = ?5
          WHERE chapter_id = ?1",
        params![
            record.chapter_id,
            record.story_time,
            record.events,
            record.outcome,
            record.updated_at
        ],
    )?;
    Ok(())
}

/// 每章最多一条，按主键 upsert。
pub fn upsert_timeline(conn: &Connection, record: &TimelineRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_timeline ({TIMELINE_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(chapter_id) DO UPDATE SET
               story_time = excluded.story_time,
               events = excluded.events,
               outcome = excluded.outcome,
               updated_at = excluded.updated_at"
        ),
        params![
            record.chapter_id,
            record.book_id,
            record.story_time,
            record.events,
            record.outcome,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_timeline(conn: &Connection, chapter_id: &str) -> AppResult<usize> {
    Ok(conn.execute(
        "DELETE FROM codex_timeline WHERE chapter_id = ?1",
        params![chapter_id],
    )?)
}
