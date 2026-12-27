//! draft 表读写。书级讨论草稿：多份挂书、不挂章，随书级联删除。
//! 标题独立成列（0011），空标题时前端显示「未命名草稿」。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct DraftRecord {
    pub id: String,
    pub book_id: String,
    pub title: String,
    pub content: String,
    pub created_at: String,
    pub updated_at: String,
}

const COLUMNS: &str = "id, book_id, title, content, created_at, updated_at";

pub fn list_by_book(conn: &Connection, book_id: &str) -> AppResult<Vec<DraftRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM draft WHERE book_id = ?1 ORDER BY updated_at DESC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn insert(conn: &Connection, record: &DraftRecord) -> AppResult<()> {
    conn.execute(
        "INSERT INTO draft (id, book_id, title, content, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            record.id,
            record.book_id,
            record.title,
            record.content,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn find(conn: &Connection, id: &str) -> AppResult<Option<DraftRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM draft WHERE id = ?1"))?;
    Ok(stmt
        .query_row(params![id], map_row)
        .optional()?)
}

/// 只更新传入的字段；自动保存频繁触发，updated_at 由调用方传入。
pub fn update(
    conn: &Connection,
    id: &str,
    title: Option<&str>,
    content: Option<&str>,
    updated_at: &str,
) -> AppResult<usize> {
    Ok(conn.execute(
        "UPDATE draft SET
            title = COALESCE(?2, title),
            content = COALESCE(?3, content),
            updated_at = ?4
          WHERE id = ?1",
        params![id, title, content, updated_at],
    )?)
}

pub fn delete(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM draft WHERE id = ?1", params![id])?)
}

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DraftRecord> {
    Ok(DraftRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        title: row.get(2)?,
        content: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}
