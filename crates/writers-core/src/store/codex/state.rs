//! codex_state：人设状态账（location / possession / role / goal / mood / health）。
//! 同实体同 key 的写入走「同类替换」：旧记录关在当前章前一章；
//! 当前章是第一章时关在当前章本身，读取时取 from 顺序号最大的一条。

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};

use super::{range, validate};
use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct StateRecord {
    pub id: String,
    pub book_id: String,
    pub entity_id: String,
    pub key: String,
    pub value: String,
    pub from_chapter_id: Option<String>,
    pub to_chapter_id: Option<String>,
    pub evidence: String,
    pub origin: String,
    pub locked: bool,
    pub created_at: String,
    pub updated_at: String,
}

const STATE_COLS: &str = "id, book_id, entity_id, key, value, from_chapter_id, to_chapter_id, evidence, origin, locked, created_at, updated_at";

fn map_state(row: &rusqlite::Row<'_>) -> rusqlite::Result<StateRecord> {
    Ok(StateRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        entity_id: row.get(2)?,
        key: row.get(3)?,
        value: row.get(4)?,
        from_chapter_id: row.get(5)?,
        to_chapter_id: row.get(6)?,
        evidence: row.get(7)?,
        origin: row.get(8)?,
        locked: row.get::<_, i64>(9)? != 0,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

pub fn list_states(conn: &Connection, book_id: &str) -> AppResult<Vec<StateRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {STATE_COLS} FROM codex_state WHERE book_id = ?1 ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_state)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_states_by_entity(conn: &Connection, entity_id: &str) -> AppResult<Vec<StateRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {STATE_COLS} FROM codex_state WHERE entity_id = ?1 ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![entity_id], map_state)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_state(conn: &Connection, id: &str) -> AppResult<Option<StateRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {STATE_COLS} FROM codex_state WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_state).optional()?)
}

pub fn insert_state(conn: &Connection, record: &StateRecord) -> AppResult<()> {
    validate::validate_enum(&record.key, super::STATE_KEYS, "状态键")?;
    validate::validate_enum(&record.origin, super::ORIGINS, "来源")?;
    // 同类替换：同实体同 key 在当前章仍有效的旧记录关掉。
    if let Some(from) = &record.from_chapter_id {
        close_replaced(conn, &record.book_id, from, &record.entity_id, &record.key, &record.id, &record.updated_at)?;
    }
    conn.execute(
        &format!(
            "INSERT INTO codex_state ({STATE_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
        ),
        params![
            record.id,
            record.book_id,
            record.entity_id,
            record.key,
            record.value,
            record.from_chapter_id,
            record.to_chapter_id,
            record.evidence,
            record.origin,
            record.locked as i64,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_state(conn: &Connection, record: &StateRecord) -> AppResult<()> {
    validate::validate_enum(&record.key, super::STATE_KEYS, "状态键")?;
    validate::validate_enum(&record.origin, super::ORIGINS, "来源")?;
    conn.execute(
        "UPDATE codex_state SET entity_id = ?2, key = ?3, value = ?4, from_chapter_id = ?5,
            to_chapter_id = ?6, evidence = ?7, origin = ?8, locked = ?9, updated_at = ?10
          WHERE id = ?1",
        params![
            record.id,
            record.entity_id,
            record.key,
            record.value,
            record.from_chapter_id,
            record.to_chapter_id,
            record.evidence,
            record.origin,
            record.locked as i64,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_state(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_state WHERE id = ?1", params![id])?)
}

/// 第 chapter_id 章时点有效的状态；同实体同 key 只留 from 顺序号最大的一条。
pub fn list_states_valid_at(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
) -> AppResult<Vec<StateRecord>> {
    let order = range::chapter_order(conn, chapter_id)?;
    let rows: Vec<StateRecord> = list_states(conn, book_id)?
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
        .collect();
    let mut best_from: HashMap<(String, String), i64> = HashMap::new();
    for record in &rows {
        let from_order = match &record.from_chapter_id {
            Some(id) => range::chapter_order(conn, id)?,
            None => 0,
        };
        let key = (record.entity_id.clone(), record.key.clone());
        let entry = best_from.entry(key).or_insert(from_order);
        if from_order > *entry {
            *entry = from_order;
        }
    }
    let mut result = Vec::with_capacity(rows.len());
    for record in rows {
        let from_order = match &record.from_chapter_id {
            Some(id) => range::chapter_order(conn, id)?,
            None => 0,
        };
        let key = (record.entity_id.clone(), record.key.clone());
        if best_from[&key] == from_order {
            result.push(record);
        }
    }
    Ok(result)
}

/// 关闭同实体同 key、在当前章仍有效的旧记录（语义与事实同类替换一致）。
fn close_replaced(
    conn: &Connection,
    book_id: &str,
    current_chapter_id: &str,
    entity_id: &str,
    key: &str,
    exclude_id: &str,
    now: &str,
) -> AppResult<()> {
    let current_order = range::chapter_order(conn, current_chapter_id)?;
    let previous = range::chapter_id_at_order(conn, book_id, current_order - 1)?;
    let rows = list_states(conn, book_id)?;
    for old in rows {
        if old.id == exclude_id || old.entity_id != entity_id || old.key != key {
            continue;
        }
        let valid = range::is_valid_at(
            conn,
            old.from_chapter_id.as_deref(),
            old.to_chapter_id.as_deref(),
            current_order,
        )?;
        if !valid {
            continue;
        }
        let to_id = previous
            .clone()
            .unwrap_or_else(|| current_chapter_id.to_string());
        conn.execute(
            "UPDATE codex_state SET to_chapter_id = ?2, updated_at = ?3 WHERE id = ?1",
            params![old.id, to_id, now],
        )?;
    }
    Ok(())
}
