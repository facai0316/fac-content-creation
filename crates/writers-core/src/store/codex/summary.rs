//! codex_chapter_summary：章摘要账，每章一行（chapter_id 主键）。

use rusqlite::{params, Connection, OptionalExtension};

use super::validate;
use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct ChapterSummaryRecord {
    pub chapter_id: String,
    pub book_id: String,
    pub summary: String,
    pub ending_mood: String,
    /// JSON 数组，剧情线 id。
    pub threads_touched: String,
    pub updated_at: String,
}

const SUMMARY_COLS: &str = "chapter_id, book_id, summary, ending_mood, threads_touched, updated_at";

fn map_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChapterSummaryRecord> {
    Ok(ChapterSummaryRecord {
        chapter_id: row.get(0)?,
        book_id: row.get(1)?,
        summary: row.get(2)?,
        ending_mood: row.get(3)?,
        threads_touched: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

/// 全书章摘要，按章节顺序排列。
pub fn list_chapter_summaries(conn: &Connection, book_id: &str) -> AppResult<Vec<ChapterSummaryRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {0} FROM codex_chapter_summary s
          JOIN chapter c ON c.id = s.chapter_id
         WHERE s.book_id = ?1 ORDER BY c.order_index ASC",
        SUMMARY_COLS
            .split(", ")
            .map(|col| format!("s.{col}"))
            .collect::<Vec<_>>()
            .join(", ")
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_summary)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_chapter_summary(conn: &Connection, chapter_id: &str) -> AppResult<Option<ChapterSummaryRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SUMMARY_COLS} FROM codex_chapter_summary WHERE chapter_id = ?1"
    ))?;
    Ok(stmt.query_row(params![chapter_id], map_summary).optional()?)
}

pub fn insert_chapter_summary(conn: &Connection, record: &ChapterSummaryRecord) -> AppResult<()> {
    validate::validate_chapter_summary(&record.summary)?;
    conn.execute(
        &format!(
            "INSERT INTO codex_chapter_summary ({SUMMARY_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
        ),
        params![
            record.chapter_id,
            record.book_id,
            record.summary,
            record.ending_mood,
            record.threads_touched,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_chapter_summary(conn: &Connection, record: &ChapterSummaryRecord) -> AppResult<()> {
    validate::validate_chapter_summary(&record.summary)?;
    conn.execute(
        "UPDATE codex_chapter_summary SET summary = ?2, ending_mood = ?3,
            threads_touched = ?4, updated_at = ?5 WHERE chapter_id = ?1",
        params![
            record.chapter_id,
            record.summary,
            record.ending_mood,
            record.threads_touched,
            record.updated_at
        ],
    )?;
    Ok(())
}

/// 每章最多一条，按主键 upsert。
pub fn upsert_chapter_summary(conn: &Connection, record: &ChapterSummaryRecord) -> AppResult<()> {
    validate::validate_chapter_summary(&record.summary)?;
    conn.execute(
        &format!(
            "INSERT INTO codex_chapter_summary ({SUMMARY_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(chapter_id) DO UPDATE SET
               summary = excluded.summary,
               ending_mood = excluded.ending_mood,
               threads_touched = excluded.threads_touched,
               updated_at = excluded.updated_at"
        ),
        params![
            record.chapter_id,
            record.book_id,
            record.summary,
            record.ending_mood,
            record.threads_touched,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_chapter_summary(conn: &Connection, chapter_id: &str) -> AppResult<usize> {
    Ok(conn.execute(
        "DELETE FROM codex_chapter_summary WHERE chapter_id = ?1",
        params![chapter_id],
    )?)
}
