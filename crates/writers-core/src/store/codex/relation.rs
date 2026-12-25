//! codex_relation：带章节生效区间的边。
//! 旧列 from_chapter / to_chapter 是章号（旧注入管线仍在用）；
//! 新列 from_chapter_id / to_chapter_id 引用 chapter(id)，插章后区间跟随章节顺序。

use rusqlite::{params, Connection, OptionalExtension};

use super::range;
use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct RelationRecord {
    pub id: String,
    pub book_id: String,
    pub from_id: String,
    pub to_id: String,
    pub relation: String,
    pub kind: String,
    pub note: String,
    /// 起始生效章号（含），旧口径。
    pub from_chapter: i64,
    /// 最后生效章号（含）；NULL = 一直生效，旧口径。
    pub to_chapter: Option<i64>,
    pub from_chapter_id: Option<String>,
    pub to_chapter_id: Option<String>,
    pub is_secret: bool,
    pub evidence: String,
    pub locked: bool,
    pub created_at: String,
    pub updated_at: String,
}

const RELATION_COLS: &str = "id, book_id, from_id, to_id, relation, kind, note, from_chapter, to_chapter, from_chapter_id, to_chapter_id, is_secret, evidence, locked, created_at, updated_at";

fn map_relation(row: &rusqlite::Row<'_>) -> rusqlite::Result<RelationRecord> {
    Ok(RelationRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        from_id: row.get(2)?,
        to_id: row.get(3)?,
        relation: row.get(4)?,
        kind: row.get(5)?,
        note: row.get(6)?,
        from_chapter: row.get(7)?,
        to_chapter: row.get(8)?,
        from_chapter_id: row.get(9)?,
        to_chapter_id: row.get(10)?,
        is_secret: row.get::<_, i64>(11)? != 0,
        evidence: row.get(12)?,
        locked: row.get::<_, i64>(13)? != 0,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

pub fn list_relations(conn: &Connection, book_id: &str) -> AppResult<Vec<RelationRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {RELATION_COLS} FROM codex_relation WHERE book_id = ?1
          ORDER BY from_chapter ASC, created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_relation)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// 第 N 章时点仍有效的关系（旧章号口径）：`from_chapter <= N` 且（未关闭或关闭章 >= N）。
pub fn list_valid_relations(conn: &Connection, book_id: &str, chapter: i64) -> AppResult<Vec<RelationRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {RELATION_COLS} FROM codex_relation WHERE book_id = ?1
           AND from_chapter <= ?2 AND (to_chapter IS NULL OR to_chapter >= ?2)
          ORDER BY created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id, chapter], map_relation)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// 第 chapter_id 章时点仍有效的关系（章节 id 区间口径）。
pub fn list_relations_valid_at(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
) -> AppResult<Vec<RelationRecord>> {
    let order = range::chapter_order(conn, chapter_id)?;
    let rows = list_relations(conn, book_id)?;
    Ok(rows
        .into_iter()
        .filter(|record| {
            range::is_valid_at(
                conn,
                record.from_chapter_id.as_deref(),
                record.to_chapter_id.as_deref(),
                order,
            )
            .unwrap_or(false)
        })
        .collect())
}

/// 两实体间的当前有效关系（任意方向），关系变更时关旧行用。
pub fn list_active_between(conn: &Connection, book_id: &str, a: &str, b: &str) -> AppResult<Vec<RelationRecord>> {
    let rows = list_relations(conn, book_id)?;
    Ok(rows
        .into_iter()
        .filter(|record| {
            record.to_chapter.is_none()
                && ((record.from_id == a && record.to_id == b)
                    || (record.from_id == b && record.to_id == a))
        })
        .collect())
}

pub fn find_relation(conn: &Connection, id: &str) -> AppResult<Option<RelationRecord>> {
    let mut stmt =
        conn.prepare(&format!("SELECT {RELATION_COLS} FROM codex_relation WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_relation).optional()?)
}

pub fn insert_relation(conn: &Connection, record: &RelationRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_relation ({RELATION_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)"
        ),
        params![
            record.id,
            record.book_id,
            record.from_id,
            record.to_id,
            record.relation,
            record.kind,
            record.note,
            record.from_chapter,
            record.to_chapter,
            record.from_chapter_id,
            record.to_chapter_id,
            record.is_secret as i64,
            record.evidence,
            record.locked as i64,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

/// 关闭一段关系的有效期（to_chapter 语义：该章起失效）。
pub fn close_relation(conn: &Connection, id: &str, to_chapter: i64, updated_at: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_relation SET to_chapter = ?2, updated_at = ?3 WHERE id = ?1 AND to_chapter IS NULL",
        params![id, to_chapter, updated_at],
    )?;
    Ok(())
}

pub fn update_relation(conn: &Connection, record: &RelationRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_relation SET from_id = ?2, to_id = ?3, relation = ?4, kind = ?5,
            note = ?6, from_chapter = ?7, to_chapter = ?8, from_chapter_id = ?9,
            to_chapter_id = ?10, is_secret = ?11, evidence = ?12, locked = ?13, updated_at = ?14
          WHERE id = ?1",
        params![
            record.id,
            record.from_id,
            record.to_id,
            record.relation,
            record.kind,
            record.note,
            record.from_chapter,
            record.to_chapter,
            record.from_chapter_id,
            record.to_chapter_id,
            record.is_secret as i64,
            record.evidence,
            record.locked as i64,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_relation(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_relation WHERE id = ?1", params![id])?)
}
