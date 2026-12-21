//! book 表读写。列表带章节数，工作台 empty 态与书架共用。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct BookRecord {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub synopsis: Option<String>,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct BookRow {
    pub book: BookRecord,
    pub chapter_count: i64,
}

pub fn list(conn: &Connection) -> AppResult<Vec<BookRow>> {
    let mut stmt = conn.prepare(
        "SELECT b.id, b.title, b.subtitle, b.synopsis, b.status, b.created_at, b.updated_at,
                (SELECT COUNT(*) FROM chapter c WHERE c.book_id = b.id) AS chapter_count
           FROM book b
       ORDER BY b.updated_at DESC",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(BookRow {
                book: BookRecord {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    subtitle: row.get(2)?,
                    synopsis: row.get(3)?,
                    status: row.get(4)?,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                },
                chapter_count: row.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find(conn: &Connection, id: &str) -> AppResult<Option<BookRow>> {
    let mut stmt = conn.prepare(
        "SELECT b.id, b.title, b.subtitle, b.synopsis, b.status, b.created_at, b.updated_at,
                (SELECT COUNT(*) FROM chapter c WHERE c.book_id = b.id) AS chapter_count
           FROM book b WHERE b.id = ?1",
    )?;
    Ok(stmt
        .query_row(params![id], |row| {
            Ok(BookRow {
                book: BookRecord {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    subtitle: row.get(2)?,
                    synopsis: row.get(3)?,
                    status: row.get(4)?,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                },
                chapter_count: row.get(7)?,
            })
        })
        .optional()?)
}

pub fn insert(conn: &Connection, record: &BookRecord) -> AppResult<()> {
    conn.execute(
        "INSERT INTO book (id, title, subtitle, synopsis, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            record.id,
            record.title,
            record.subtitle,
            record.synopsis,
            record.status,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update(conn: &Connection, record: &BookRecord) -> AppResult<usize> {
    Ok(conn.execute(
        "UPDATE book SET title = ?2, subtitle = ?3, synopsis = ?4, status = ?5, updated_at = ?6
          WHERE id = ?1",
        params![
            record.id,
            record.title,
            record.subtitle,
            record.synopsis,
            record.status,
            record.updated_at
        ],
    )?)
}

pub fn delete(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM book WHERE id = ?1", params![id])?)
}
