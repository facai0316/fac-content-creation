//! codex_alias：实体别名账。检索与实体识别只认实体名或别名整体出现。

use rusqlite::{params, Connection, OptionalExtension};

use super::validate;
use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct AliasRecord {
    pub id: String,
    pub book_id: String,
    pub entity_id: String,
    pub alias: String,
    pub created_at: String,
    /// 供同步 LWW 合并；别名更新走「删旧行 + 写同 id 新行」，写新行时取当前时刻。
    pub updated_at: String,
}

const ALIAS_COLS: &str = "id, book_id, entity_id, alias, created_at, updated_at";

fn map_alias(row: &rusqlite::Row<'_>) -> rusqlite::Result<AliasRecord> {
    Ok(AliasRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        entity_id: row.get(2)?,
        alias: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

pub fn list_aliases(conn: &Connection, book_id: &str) -> AppResult<Vec<AliasRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ALIAS_COLS} FROM codex_alias WHERE book_id = ?1 ORDER BY created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_alias)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_aliases_by_entity(conn: &Connection, entity_id: &str) -> AppResult<Vec<AliasRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ALIAS_COLS} FROM codex_alias WHERE entity_id = ?1 ORDER BY created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![entity_id], map_alias)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_alias(conn: &Connection, id: &str) -> AppResult<Option<AliasRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {ALIAS_COLS} FROM codex_alias WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_alias).optional()?)
}

/// 登记别名：非空校验 + (book_id, alias) 唯一约束（重复时由数据库报错）。
pub fn insert_alias(conn: &Connection, record: &AliasRecord) -> AppResult<()> {
    validate::validate_alias(&record.alias)?;
    conn.execute(
        &format!(
            "INSERT INTO codex_alias ({ALIAS_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
        ),
        params![
            record.id,
            record.book_id,
            record.entity_id,
            record.alias,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_alias(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_alias WHERE id = ?1", params![id])?)
}

/// 实体名同步进别名表：id 用确定性前缀（alias_<entity_id>），
/// 改名时替换同名行；别名值与其他实体冲突时跳过（检索仍会命中实体名本身）。
pub fn upsert_name_alias(
    conn: &Connection,
    book_id: &str,
    entity_id: &str,
    name: &str,
    created_at: &str,
) -> AppResult<()> {
    let id = format!("alias_{entity_id}");
    conn.execute("DELETE FROM codex_alias WHERE id = ?1", params![id])?;
    conn.execute(
        "INSERT OR IGNORE INTO codex_alias (id, book_id, entity_id, alias, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, book_id, entity_id, name, created_at, created_at],
    )?;
    Ok(())
}
