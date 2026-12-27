//! codex_entity：实体（图谱节点）。

use rusqlite::{params, Connection, OptionalExtension};

use super::alias;
use super::validate;
use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct EntityRecord {
    pub id: String,
    pub book_id: String,
    pub category: String,
    pub name: String,
    pub aliases: String,
    /// 一句话简介（不超过 100 字）。
    pub summary: String,
    pub status: String,
    /// 是否基石。
    pub is_pinned: bool,
    pub source: String,
    pub bio: String,
    pub image_ref: Option<String>,
    pub prototype: String,
    pub faction_id: Option<String>,
    pub locked_fields: String,
    pub last_chapter: Option<i64>,
    /// 首次出场章号（新实体入账时与 last_chapter 一起写入）。
    pub first_chapter: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

const ENTITY_COLS: &str = "id, book_id, category, name, aliases, summary, status, is_pinned, source, bio, image_ref, prototype, faction_id, locked_fields, last_chapter, first_chapter, created_at, updated_at";

fn map_entity(row: &rusqlite::Row<'_>) -> rusqlite::Result<EntityRecord> {
    Ok(EntityRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        category: row.get(2)?,
        name: row.get(3)?,
        aliases: row.get(4)?,
        summary: row.get(5)?,
        status: row.get(6)?,
        is_pinned: row.get::<_, i64>(7)? != 0,
        source: row.get(8)?,
        bio: row.get(9)?,
        image_ref: row.get(10)?,
        prototype: row.get(11)?,
        faction_id: row.get(12)?,
        locked_fields: row.get(13)?,
        last_chapter: row.get(14)?,
        first_chapter: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
    })
}

pub fn list_entities(conn: &Connection, book_id: &str) -> AppResult<Vec<EntityRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ENTITY_COLS} FROM codex_entity WHERE book_id = ?1 ORDER BY category ASC, name ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_entity)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_entity(conn: &Connection, id: &str) -> AppResult<Option<EntityRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {ENTITY_COLS} FROM codex_entity WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_entity).optional()?)
}

/// 按 name / 别名 JSON / 别名表精确解析实体（大小写不敏感），提案物化与 Agent 工具共用。
pub fn find_entity_by_name(
    conn: &Connection,
    book_id: &str,
    name: &str,
) -> AppResult<Option<EntityRecord>> {
    let rows = list_entities(conn, book_id)?;
    let target = name.trim().to_lowercase();
    if let Some(record) = rows
        .iter()
        .find(|record| record.name.trim().to_lowercase() == target)
    {
        return Ok(Some(record.clone()));
    }
    if let Some(record) = rows.iter().find(|record| {
        serde_json::from_str::<Vec<String>>(&record.aliases)
            .unwrap_or_default()
            .iter()
            .any(|alias| alias.trim().to_lowercase() == target)
    }) {
        return Ok(Some(record.clone()));
    }
    // 别名表整体匹配（不做子串包含）。
    let mut stmt = conn.prepare("SELECT entity_id, alias FROM codex_alias WHERE book_id = ?1")?;
    let pairs = stmt
        .query_map(params![book_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let matched = pairs
        .iter()
        .find(|(_, alias)| alias.trim().to_lowercase() == target)
        .map(|(entity_id, _)| entity_id.clone());
    Ok(matched.and_then(|id| rows.into_iter().find(|record| record.id == id)))
}

pub fn insert_entity(conn: &Connection, record: &EntityRecord) -> AppResult<()> {
    validate::validate_entity_summary(&record.summary)?;
    conn.execute(
        &format!(
            "INSERT INTO codex_entity ({ENTITY_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)"
        ),
        params![
            record.id,
            record.book_id,
            record.category,
            record.name,
            record.aliases,
            record.summary,
            record.status,
            record.is_pinned as i64,
            record.source,
            record.bio,
            record.image_ref,
            record.prototype,
            record.faction_id,
            record.locked_fields,
            record.last_chapter,
            record.first_chapter,
            record.created_at,
            record.updated_at
        ],
    )?;
    alias::upsert_name_alias(
        conn,
        &record.book_id,
        &record.id,
        &record.name,
        &record.created_at,
    )?;
    Ok(())
}

pub fn update_entity(conn: &Connection, record: &EntityRecord) -> AppResult<()> {
    validate::validate_entity_summary(&record.summary)?;
    conn.execute(
        "UPDATE codex_entity SET category = ?2, name = ?3, aliases = ?4, summary = ?5,
            status = ?6, is_pinned = ?7, bio = ?8, image_ref = ?9, prototype = ?10,
            faction_id = ?11, locked_fields = ?12, last_chapter = ?13, first_chapter = ?14,
            updated_at = ?15
          WHERE id = ?1",
        params![
            record.id,
            record.category,
            record.name,
            record.aliases,
            record.summary,
            record.status,
            record.is_pinned as i64,
            record.bio,
            record.image_ref,
            record.prototype,
            record.faction_id,
            record.locked_fields,
            record.last_chapter,
            record.first_chapter,
            record.updated_at
        ],
    )?;
    alias::upsert_name_alias(
        conn,
        &record.book_id,
        &record.id,
        &record.name,
        &record.updated_at,
    )?;
    Ok(())
}

/// 删除实体：事实 / 状态 / 别名 / 知情随外键级联清掉，
/// 作战图 cast 与剧情线 parties 里的 JSON 引用在删除前手工摘除。
pub fn delete_entity(conn: &Connection, id: &str) -> AppResult<usize> {
    let book_id: Option<String> = conn
        .query_row(
            "SELECT book_id FROM codex_entity WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(book_id) = book_id else {
        return Ok(0);
    };
    super::plan::remove_entity_refs(conn, &book_id, id)?;
    super::thread::remove_entity_refs(conn, &book_id, id)?;    Ok(conn.execute("DELETE FROM codex_entity WHERE id = ?1", params![id])?)
}
