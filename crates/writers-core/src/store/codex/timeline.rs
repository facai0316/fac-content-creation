//! codex_timeline：时间线账，每章一行，events 为 JSON 数组。
//! 章节已存在的行带 chapter_id；章节还没创建时可以按章号预埋（chapter_id 为空），
//! 等该章写入时间线时合并过去。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct TimelineRecord {
    pub id: String,
    /// 对应章节；预埋行（章节尚不存在）为 None。
    pub chapter_id: Option<String>,
    pub book_id: String,
    /// 章号（从 1 起）。
    pub chapter_no: i64,
    pub story_time: String,
    /// JSON 数组。
    pub events: String,
    pub outcome: String,
    pub updated_at: String,
}

const TIMELINE_COLS: &str = "id, chapter_id, book_id, chapter_no, story_time, events, outcome, updated_at";

fn map_timeline(row: &rusqlite::Row<'_>) -> rusqlite::Result<TimelineRecord> {
    Ok(TimelineRecord {
        id: row.get(0)?,
        chapter_id: row.get(1)?,
        book_id: row.get(2)?,
        chapter_no: row.get(3)?,
        story_time: row.get(4)?,
        events: row.get(5)?,
        outcome: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

/// 全书时间线，按章号排列。已存在章节的行先把章号同步成当前章序
/// （中间插章会让后续章节的章号变化，预埋行按写作时的章号保留）。
pub fn list_timelines(conn: &Connection, book_id: &str) -> AppResult<Vec<TimelineRecord>> {
    conn.execute(
        "UPDATE codex_timeline SET chapter_no = (
             SELECT c.order_index + 1 FROM chapter c WHERE c.id = codex_timeline.chapter_id
         )
         WHERE book_id = ?1 AND chapter_id IS NOT NULL",
        params![book_id],
    )?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {0} FROM codex_timeline t
          LEFT JOIN chapter c ON c.id = t.chapter_id
         WHERE t.book_id = ?1
         ORDER BY t.chapter_no ASC",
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

/// 按章节 id 取时间线。
pub fn find_timeline(conn: &Connection, chapter_id: &str) -> AppResult<Option<TimelineRecord>> {
    let mut stmt =
        conn.prepare(&format!("SELECT {TIMELINE_COLS} FROM codex_timeline WHERE chapter_id = ?1"))?;
    Ok(stmt.query_row(params![chapter_id], map_timeline).optional()?)
}

/// 按章号取时间线：该章已存在时取它的行，否则取这个章号的预埋行。
pub fn find_timeline_at(
    conn: &Connection,
    book_id: &str,
    chapter_no: i64,
) -> AppResult<Option<TimelineRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {cols} FROM codex_timeline t
          LEFT JOIN chapter c ON c.id = t.chapter_id AND c.book_id = ?1 AND c.order_index = ?2 - 1
         WHERE t.book_id = ?1 AND (c.id IS NOT NULL OR (t.chapter_id IS NULL AND t.chapter_no = ?2))
         ORDER BY c.id IS NULL
         LIMIT 1",
        cols = TIMELINE_COLS
            .split(", ")
            .map(|col| format!("t.{col}"))
            .collect::<Vec<_>>()
            .join(", ")
    ))?;
    Ok(stmt.query_row(params![book_id, chapter_no], map_timeline).optional()?)
}

fn insert_timeline(conn: &Connection, record: &TimelineRecord) -> AppResult<()> {
    conn.execute(
        &format!("INSERT INTO codex_timeline ({TIMELINE_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"),
        params![
            record.id,
            record.chapter_id,
            record.book_id,
            record.chapter_no,
            record.story_time,
            record.events,
            record.outcome,
            record.updated_at
        ],
    )?;
    Ok(())
}

fn update_timeline(conn: &Connection, record: &TimelineRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_timeline SET chapter_id = ?2, story_time = ?4, events = ?5, outcome = ?6, updated_at = ?7
          WHERE id = ?1",
        params![
            record.id,
            record.chapter_id,
            record.chapter_no,
            record.story_time,
            record.events,
            record.outcome,
            record.updated_at
        ],
    )?;
    Ok(())
}

/// 写入一章的时间线。同一章最多一行，先找已有的行并到上面（该章已存在就取
/// 它的行，否则取这个章号的预埋行），都没有才新增；章号以当前章序为准。
pub fn upsert_timeline(conn: &Connection, record: &TimelineRecord) -> AppResult<()> {
    let chapter_no = match &record.chapter_id {
        Some(chapter_id) => crate::store::codex::range::chapter_order(conn, chapter_id)?,
        None => record.chapter_no,
    };
    match find_timeline_at(conn, &record.book_id, chapter_no)? {
        Some(row) => update_timeline(
            conn,
            &TimelineRecord {
                id: row.id,
                // 已有预埋行：该章真正写入时间线时并到章节上。
                chapter_id: record.chapter_id.clone().or(row.chapter_id),
                chapter_no,
                ..record.clone()
            },
        ),
        None => insert_timeline(conn, &TimelineRecord { chapter_no, ..record.clone() }),
    }
}

/// 按章节 id 删除（章节删除时级联之外的显式删除）。
pub fn delete_timeline(conn: &Connection, chapter_id: &str) -> AppResult<usize> {
    Ok(conn.execute(
        "DELETE FROM codex_timeline WHERE chapter_id = ?1",
        params![chapter_id],
    )?)
}

/// 按章号删除预埋行（撤销预埋时间线的入账）。
pub fn delete_planted_timeline(conn: &Connection, book_id: &str, chapter_no: i64) -> AppResult<usize> {
    Ok(conn.execute(
        "DELETE FROM codex_timeline WHERE book_id = ?1 AND chapter_no = ?2 AND chapter_id IS NULL",
        params![book_id, chapter_no],
    )?)
}
