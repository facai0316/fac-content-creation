//! codex_style_profile / codex_style_sample：文风账。
//! 每本书最多 1 段启用的样章；启用即注入，不作为候选池维护。

use rusqlite::{params, Connection, OptionalExtension};

use super::validate;
use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct StyleProfileRecord {
    pub book_id: String,
    /// JSON 数组。
    pub banned_words: String,
    /// JSON 数组。
    pub must_keep: String,
    /// JSON 数组，每项含 entity_id、style、catchphrase。
    pub character_voice: String,
    pub updated_at: String,
}

const PROFILE_COLS: &str = "book_id, banned_words, must_keep, character_voice, updated_at";

fn map_profile(row: &rusqlite::Row<'_>) -> rusqlite::Result<StyleProfileRecord> {
    Ok(StyleProfileRecord {
        book_id: row.get(0)?,
        banned_words: row.get(1)?,
        must_keep: row.get(2)?,
        character_voice: row.get(3)?,
        updated_at: row.get(4)?,
    })
}

pub fn find_style_profile(conn: &Connection, book_id: &str) -> AppResult<Option<StyleProfileRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {PROFILE_COLS} FROM codex_style_profile WHERE book_id = ?1"
    ))?;
    Ok(stmt.query_row(params![book_id], map_profile).optional()?)
}

/// 每本书一条，按主键 upsert。
pub fn upsert_style_profile(conn: &Connection, record: &StyleProfileRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_style_profile ({PROFILE_COLS}) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(book_id) DO UPDATE SET
               banned_words = excluded.banned_words,
               must_keep = excluded.must_keep,
               character_voice = excluded.character_voice,
               updated_at = excluded.updated_at"
        ),
        params![
            record.book_id,
            record.banned_words,
            record.must_keep,
            record.character_voice,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_style_profile(conn: &Connection, book_id: &str) -> AppResult<usize> {
    Ok(conn.execute(
        "DELETE FROM codex_style_profile WHERE book_id = ?1",
        params![book_id],
    )?)
}

// ---------- 样章 ----------

#[derive(Debug, Clone)]
pub struct StyleSampleRecord {
    pub id: String,
    pub book_id: String,
    pub text: String,
    pub source_chapter_id: Option<String>,
    pub active: bool,
    pub created_at: String,
}

const SAMPLE_COLS: &str = "id, book_id, text, source_chapter_id, active, created_at";

fn map_sample(row: &rusqlite::Row<'_>) -> rusqlite::Result<StyleSampleRecord> {
    Ok(StyleSampleRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        text: row.get(2)?,
        source_chapter_id: row.get(3)?,
        active: row.get::<_, i64>(4)? != 0,
        created_at: row.get(5)?,
    })
}

pub fn list_style_samples(conn: &Connection, book_id: &str) -> AppResult<Vec<StyleSampleRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SAMPLE_COLS} FROM codex_style_sample WHERE book_id = ?1 ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_sample)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_style_sample(conn: &Connection, id: &str) -> AppResult<Option<StyleSampleRecord>> {
    let mut stmt =
        conn.prepare(&format!("SELECT {SAMPLE_COLS} FROM codex_style_sample WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_sample).optional()?)
}

/// 登记样章：文本不超过 300 字；active = 1 时先关掉本书其他启用段（每本书最多 1 段）。
pub fn insert_style_sample(conn: &Connection, record: &StyleSampleRecord) -> AppResult<()> {
    validate::validate_style_sample_text(&record.text)?;
    if record.active {
        deactivate_others(conn, &record.book_id, None)?;
    }
    conn.execute(
        &format!(
            "INSERT INTO codex_style_sample ({SAMPLE_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
        ),
        params![
            record.id,
            record.book_id,
            record.text,
            record.source_chapter_id,
            record.active as i64,
            record.created_at
        ],
    )?;
    Ok(())
}

pub fn update_style_sample(conn: &Connection, record: &StyleSampleRecord) -> AppResult<()> {
    validate::validate_style_sample_text(&record.text)?;
    if record.active {
        deactivate_others(conn, &record.book_id, Some(&record.id))?;
    }
    conn.execute(
        "UPDATE codex_style_sample SET text = ?2, source_chapter_id = ?3, active = ?4 WHERE id = ?1",
        params![
            record.id,
            record.text,
            record.source_chapter_id,
            record.active as i64
        ],
    )?;
    Ok(())
}

/// 启用/停用一段样章；启用时先关掉其他启用段。
pub fn set_style_sample_active(
    conn: &Connection,
    id: &str,
    active: bool,
) -> AppResult<()> {
    if active {
        let book_id: String = conn.query_row(
            "SELECT book_id FROM codex_style_sample WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )?;
        deactivate_others(conn, &book_id, Some(id))?;
    }
    conn.execute(
        "UPDATE codex_style_sample SET active = ?2 WHERE id = ?1",
        params![id, active as i64],
    )?;
    Ok(())
}

pub fn delete_style_sample(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute(
        "DELETE FROM codex_style_sample WHERE id = ?1",
        params![id],
    )?)
}

fn deactivate_others(conn: &Connection, book_id: &str, exclude_id: Option<&str>) -> AppResult<()> {
    match exclude_id {
        Some(id) => {
            conn.execute(
                "UPDATE codex_style_sample SET active = 0 WHERE book_id = ?1 AND active = 1 AND id != ?2",
                params![book_id, id],
            )?;
        }
        None => {
            conn.execute(
                "UPDATE codex_style_sample SET active = 0 WHERE book_id = ?1 AND active = 1",
                params![book_id],
            )?;
        }
    }
    Ok(())
}
