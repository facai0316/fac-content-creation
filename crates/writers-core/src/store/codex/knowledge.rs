//! codex_knowledge：知情账——谁在哪一章、通过什么方式知道了哪条事实/关系/剧情线。

use rusqlite::{params, Connection, OptionalExtension};

use super::validate;
use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct KnowledgeRecord {
    pub id: String,
    pub book_id: String,
    pub knower_id: String,
    pub target_type: String,
    pub target_id: String,
    pub learned_chapter_id: Option<String>,
    pub how: String,
    pub created_at: String,
    pub updated_at: String,
}

const KNOWLEDGE_COLS: &str = "id, book_id, knower_id, target_type, target_id, learned_chapter_id, how, created_at, updated_at";

fn map_knowledge(row: &rusqlite::Row<'_>) -> rusqlite::Result<KnowledgeRecord> {
    Ok(KnowledgeRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        knower_id: row.get(2)?,
        target_type: row.get(3)?,
        target_id: row.get(4)?,
        learned_chapter_id: row.get(5)?,
        how: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

pub fn list_knowledge(conn: &Connection, book_id: &str) -> AppResult<Vec<KnowledgeRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {KNOWLEDGE_COLS} FROM codex_knowledge WHERE book_id = ?1 ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_knowledge)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_knowledge_by_knower(conn: &Connection, knower_id: &str) -> AppResult<Vec<KnowledgeRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {KNOWLEDGE_COLS} FROM codex_knowledge WHERE knower_id = ?1 ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![knower_id], map_knowledge)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_knowledge(conn: &Connection, id: &str) -> AppResult<Option<KnowledgeRecord>> {
    let mut stmt =
        conn.prepare(&format!("SELECT {KNOWLEDGE_COLS} FROM codex_knowledge WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_knowledge).optional()?)
}

/// 登记知情：target_type / how 枚举校验；(knower, target_type, target_id, learned_chapter)
/// 唯一约束由数据库兜底。
pub fn insert_knowledge(conn: &Connection, record: &KnowledgeRecord) -> AppResult<()> {
    validate::validate_enum(&record.target_type, super::KNOWLEDGE_TARGET_TYPES, "知情对象类型")?;
    validate::validate_enum(&record.how, super::KNOWLEDGE_HOW, "知情方式")?;
    conn.execute(
        &format!(
            "INSERT INTO codex_knowledge ({KNOWLEDGE_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
        ),
        params![
            record.id,
            record.book_id,
            record.knower_id,
            record.target_type,
            record.target_id,
            record.learned_chapter_id,
            record.how,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_knowledge(conn: &Connection, record: &KnowledgeRecord) -> AppResult<()> {
    validate::validate_enum(&record.target_type, super::KNOWLEDGE_TARGET_TYPES, "知情对象类型")?;
    validate::validate_enum(&record.how, super::KNOWLEDGE_HOW, "知情方式")?;
    conn.execute(
        "UPDATE codex_knowledge SET knower_id = ?2, target_type = ?3, target_id = ?4,
            learned_chapter_id = ?5, how = ?6, updated_at = ?7 WHERE id = ?1",
        params![
            record.id,
            record.knower_id,
            record.target_type,
            record.target_id,
            record.learned_chapter_id,
            record.how,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_knowledge(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_knowledge WHERE id = ?1", params![id])?)
}
