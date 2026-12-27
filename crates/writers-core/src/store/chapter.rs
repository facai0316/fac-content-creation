//! chapter 表读写。本轮只做落库与列表，编辑能力在后续版本补齐。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct ChapterRecord {
    pub id: String,
    pub book_id: String,
    pub title: String,
    pub order_index: i64,
    pub content: String,
    pub word_count: i64,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

pub fn list_by_book(conn: &Connection, book_id: &str) -> AppResult<Vec<ChapterRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, book_id, title, order_index, content, word_count, status, created_at, updated_at
           FROM chapter WHERE book_id = ?1 ORDER BY order_index ASC, created_at ASC",
    )?;
    let rows = stmt
        .query_map(params![book_id], |row| {
            Ok(ChapterRecord {
                id: row.get(0)?,
                book_id: row.get(1)?,
                title: row.get(2)?,
                order_index: row.get(3)?,
                content: row.get(4)?,
                word_count: row.get(5)?,
                status: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn insert(conn: &Connection, record: &ChapterRecord) -> AppResult<()> {
    conn.execute(
        "INSERT INTO chapter (id, book_id, title, order_index, content, word_count, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            record.id,
            record.book_id,
            record.title,
            record.order_index,
            record.content,
            record.word_count,
            record.status,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn find(conn: &Connection, id: &str) -> AppResult<Option<ChapterRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, book_id, title, order_index, content, word_count, status, created_at, updated_at
           FROM chapter WHERE id = ?1",
    )?;
    Ok(stmt
        .query_row(params![id], |row| {
            Ok(ChapterRecord {
                id: row.get(0)?,
                book_id: row.get(1)?,
                title: row.get(2)?,
                order_index: row.get(3)?,
                content: row.get(4)?,
                word_count: row.get(5)?,
                status: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })
        .optional()?)
}

/// 按章号（order_index，从 0 计）取章节；正文工具跨章读取用。
pub fn find_by_order(
    conn: &Connection,
    book_id: &str,
    order_index: i64,
) -> AppResult<Option<ChapterRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, book_id, title, order_index, content, word_count, status, created_at, updated_at
           FROM chapter WHERE book_id = ?1 AND order_index = ?2",
    )?;
    Ok(stmt
        .query_row(params![book_id, order_index], |row| {
            Ok(ChapterRecord {
                id: row.get(0)?,
                book_id: row.get(1)?,
                title: row.get(2)?,
                order_index: row.get(3)?,
                content: row.get(4)?,
                word_count: row.get(5)?,
                status: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })
        .optional()?)
}

/// 只更新传入的字段；自动保存时只有 content/word_count 会变。
pub fn update(
    conn: &Connection,
    id: &str,
    content: Option<&str>,
    word_count: Option<i64>,
    title: Option<&str>,
    status: Option<&str>,
    updated_at: &str,
) -> AppResult<usize> {
    Ok(conn.execute(
        "UPDATE chapter SET
            content = COALESCE(?2, content),
            word_count = COALESCE(?3, word_count),
            title = COALESCE(?4, title),
            status = COALESCE(?5, status),
            updated_at = ?6
          WHERE id = ?1",
        params![id, content, word_count, title, status, updated_at],
    )?)
}

/// 只更新正文与字数（流水线入稿用），不动标题、状态等其他字段。
/// 字数口径与 update_chapter 一致：去掉所有空白字符后的字符数。
pub fn set_content(
    conn: &Connection,
    id: &str,
    content: &str,
    updated_at: &str,
) -> AppResult<usize> {
    let word_count = content.chars().filter(|c| !c.is_whitespace()).count() as i64;
    Ok(conn.execute(
        "UPDATE chapter SET content = ?2, word_count = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, content, word_count, updated_at],
    )?)
}

pub fn next_order_index(conn: &Connection, book_id: &str) -> AppResult<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(MAX(order_index), -1) + 1 FROM chapter WHERE book_id = ?1",
        params![book_id],
        |row| row.get(0),
    )?)
}
