//! codex_entry：旧版条目表（legacy）。
//! 0007 已把 profile / rule / note 条目搬迁进 codex_fact，
//! 此表保留文风类条目（kind = style）与历史行，接口继续供命令层使用。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct EntryRecord {
    pub id: String,
    pub book_id: String,
    pub entity_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub content: String,
    pub is_pinned: bool,
    /// 起始生效章号（含），旧口径。
    pub from_chapter: i64,
    /// 最后生效章号（含）；NULL = 一直生效，旧口径。
    pub to_chapter: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

const ENTRY_COLS: &str =
    "id, book_id, entity_id, kind, title, content, is_pinned, from_chapter, to_chapter, created_at, updated_at";

fn map_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<EntryRecord> {
    Ok(EntryRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        entity_id: row.get(2)?,
        kind: row.get(3)?,
        title: row.get(4)?,
        content: row.get(5)?,
        is_pinned: row.get::<_, i64>(6)? != 0,
        from_chapter: row.get(7)?,
        to_chapter: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

pub fn list_entries(conn: &Connection, book_id: &str) -> AppResult<Vec<EntryRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ENTRY_COLS} FROM codex_entry WHERE book_id = ?1 ORDER BY is_pinned DESC, created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_entry)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// 第 chapter 章时点有效的条目：from_chapter（含）起、to_chapter（含）止。
pub fn list_valid_entries(conn: &Connection, book_id: &str, chapter: i64) -> AppResult<Vec<EntryRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ENTRY_COLS} FROM codex_entry WHERE book_id = ?1
           AND from_chapter <= ?2 AND (to_chapter IS NULL OR to_chapter >= ?2)
          ORDER BY is_pinned DESC, created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id, chapter], map_entry)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// 实体 + 标题定位未过期条目（提案物化关旧行用）。
pub fn list_open_entries_by_title(
    conn: &Connection,
    book_id: &str,
    entity_id: &str,
    title: &str,
) -> AppResult<Vec<EntryRecord>> {
    let rows = list_entries(conn, book_id)?;
    Ok(rows
        .into_iter()
        .filter(|record| {
            record.entity_id.as_deref() == Some(entity_id)
                && record.title == title
                && record.to_chapter.is_none()
        })
        .collect())
}

pub fn find_entry(conn: &Connection, id: &str) -> AppResult<Option<EntryRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {ENTRY_COLS} FROM codex_entry WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_entry).optional()?)
}

pub fn insert_entry(conn: &Connection, record: &EntryRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_entry ({ENTRY_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
        ),
        params![
            record.id,
            record.book_id,
            record.entity_id,
            record.kind,
            record.title,
            record.content,
            record.is_pinned as i64,
            record.from_chapter,
            record.to_chapter,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_entry(conn: &Connection, record: &EntryRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_entry SET entity_id = ?2, kind = ?3, title = ?4, content = ?5,
            is_pinned = ?6, from_chapter = ?7, to_chapter = ?8, updated_at = ?9 WHERE id = ?1",
        params![
            record.id,
            record.entity_id,
            record.kind,
            record.title,
            record.content,
            record.is_pinned as i64,
            record.from_chapter,
            record.to_chapter,
            record.updated_at
        ],
    )?;
    Ok(())
}

/// 关闭条目（第 to_chapter 章含此前生效），仅对未关闭的行生效。
pub fn close_entry(conn: &Connection, id: &str, to_chapter: i64, updated_at: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_entry SET to_chapter = ?2, updated_at = ?3 WHERE id = ?1 AND to_chapter IS NULL",
        params![id, to_chapter, updated_at],
    )?;
    Ok(())
}

pub fn delete_entry(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_entry WHERE id = ?1", params![id])?)
}
