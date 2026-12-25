//! codex_event：历程事件表（legacy）。
//! 0007 已把带章号的事件聚合进 codex_timeline，此表保留旧接口供命令层使用。

use rusqlite::{params, Connection};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct EventRecord {
    pub id: String,
    pub book_id: String,
    pub entity_id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub chapter_index: Option<i64>,
    pub story_time: String,
    pub importance: i64,
    pub created_at: String,
    pub updated_at: String,
}

const EVENT_COLS: &str =
    "id, book_id, entity_id, kind, title, detail, chapter_index, story_time, importance, created_at, updated_at";

fn map_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<EventRecord> {
    Ok(EventRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        entity_id: row.get(2)?,
        kind: row.get(3)?,
        title: row.get(4)?,
        detail: row.get(5)?,
        chapter_index: row.get(6)?,
        story_time: row.get(7)?,
        importance: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

/// 全书事件流：开篇前历史（NULL 章）在最前，其余按章节升序。
pub fn list_events(conn: &Connection, book_id: &str) -> AppResult<Vec<EventRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {EVENT_COLS} FROM codex_event WHERE book_id = ?1
          ORDER BY chapter_index IS NOT NULL ASC, COALESCE(chapter_index, 0) ASC, created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_event)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_events_by_entity(conn: &Connection, entity_id: &str) -> AppResult<Vec<EventRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {EVENT_COLS} FROM codex_event WHERE entity_id = ?1
          ORDER BY chapter_index IS NOT NULL ASC, COALESCE(chapter_index, 0) ASC, created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![entity_id], map_event)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn insert_event(conn: &Connection, record: &EventRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_event ({EVENT_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
        ),
        params![
            record.id,
            record.book_id,
            record.entity_id,
            record.kind,
            record.title,
            record.detail,
            record.chapter_index,
            record.story_time,
            record.importance,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_event(conn: &Connection, record: &EventRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_event SET entity_id = ?2, kind = ?3, title = ?4, detail = ?5,
            chapter_index = ?6, story_time = ?7, importance = ?8, updated_at = ?9 WHERE id = ?1",
        params![
            record.id,
            record.entity_id,
            record.kind,
            record.title,
            record.detail,
            record.chapter_index,
            record.story_time,
            record.importance,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_event(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_event WHERE id = ?1", params![id])?)
}
