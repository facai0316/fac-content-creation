//! codex_fact：原子事实账。slot 非空的事实参与「同类替换」：
//! 同实体同 slot 在当前章仍有效的旧记录会被关闭（to_chapter_id = 当前章前一章；
//! 当前章是第一章时关在当前章本身，读取时取 from 顺序号最大的一条）。

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};

use super::{range, validate};
use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct FactRecord {
    pub id: String,
    pub book_id: String,
    /// 空 = 全书级事实。
    pub entity_id: Option<String>,
    pub text: String,
    pub facet: String,
    pub slot: Option<String>,
    /// JSON 或 NULL。
    pub limits: Option<String>,
    pub from_chapter_id: Option<String>,
    pub to_chapter_id: Option<String>,
    pub source_chapter_id: Option<String>,
    pub evidence: String,
    pub origin: String,
    pub locked: bool,
    pub is_pinned: bool,
    pub created_at: String,
    pub updated_at: String,
}

const FACT_COLS: &str = "id, book_id, entity_id, text, facet, slot, limits, from_chapter_id, to_chapter_id, source_chapter_id, evidence, origin, locked, is_pinned, created_at, updated_at";

fn map_fact(row: &rusqlite::Row<'_>) -> rusqlite::Result<FactRecord> {
    Ok(FactRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        entity_id: row.get(2)?,
        text: row.get(3)?,
        facet: row.get(4)?,
        slot: row.get(5)?,
        limits: row.get(6)?,
        from_chapter_id: row.get(7)?,
        to_chapter_id: row.get(8)?,
        source_chapter_id: row.get(9)?,
        evidence: row.get(10)?,
        origin: row.get(11)?,
        locked: row.get::<_, i64>(12)? != 0,
        is_pinned: row.get::<_, i64>(13)? != 0,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

pub fn list_facts(conn: &Connection, book_id: &str) -> AppResult<Vec<FactRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {FACT_COLS} FROM codex_fact WHERE book_id = ?1 ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_fact)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_facts_by_entity(conn: &Connection, entity_id: &str) -> AppResult<Vec<FactRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {FACT_COLS} FROM codex_fact WHERE entity_id = ?1 ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![entity_id], map_fact)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_fact(conn: &Connection, id: &str) -> AppResult<Option<FactRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {FACT_COLS} FROM codex_fact WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_fact).optional()?)
}

pub fn insert_fact(conn: &Connection, record: &FactRecord) -> AppResult<()> {
    validate::validate_fact(record)?;
    if record.is_pinned {
        validate::ensure_pinned_fact_slot(conn, &record.book_id, None)?;
    }
    // slot 非空且带起点章时做同类替换；slot 为空不替换。
    if let (Some(slot), Some(from)) = (&record.slot, &record.from_chapter_id) {
        close_replaced(conn, &record.book_id, from, record.entity_id.as_deref(), slot, &record.id, &record.updated_at)?;
    }
    conn.execute(
        &format!(
            "INSERT INTO codex_fact ({FACT_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)"
        ),
        params![
            record.id,
            record.book_id,
            record.entity_id,
            record.text,
            record.facet,
            record.slot,
            record.limits,
            record.from_chapter_id,
            record.to_chapter_id,
            record.source_chapter_id,
            record.evidence,
            record.origin,
            record.locked as i64,
            record.is_pinned as i64,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_fact(conn: &Connection, record: &FactRecord) -> AppResult<()> {
    validate::validate_fact(record)?;
    if record.is_pinned {
        validate::ensure_pinned_fact_slot(conn, &record.book_id, Some(&record.id))?;
    }
    conn.execute(
        "UPDATE codex_fact SET entity_id = ?2, text = ?3, facet = ?4, slot = ?5, limits = ?6,
            from_chapter_id = ?7, to_chapter_id = ?8, source_chapter_id = ?9, evidence = ?10,
            origin = ?11, locked = ?12, is_pinned = ?13, updated_at = ?14
          WHERE id = ?1",
        params![
            record.id,
            record.entity_id,
            record.text,
            record.facet,
            record.slot,
            record.limits,
            record.from_chapter_id,
            record.to_chapter_id,
            record.source_chapter_id,
            record.evidence,
            record.origin,
            record.locked as i64,
            record.is_pinned as i64,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_fact(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_fact WHERE id = ?1", params![id])?)
}

/// 第 chapter_id 章时点有效的事实；同实体同 slot 的重叠行只留 from 顺序号最大的一条。
pub fn list_facts_valid_at(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
) -> AppResult<Vec<FactRecord>> {
    let order = range::chapter_order(conn, chapter_id)?;
    let rows: Vec<FactRecord> = list_facts(conn, book_id)?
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
    // 同实体同 slot 取 from 顺序号最大的一条（同类替换读取规则）。
    let mut best_from: HashMap<(Option<String>, String), i64> = HashMap::new();
    for record in &rows {
        if let Some(slot) = &record.slot {
            let key = (record.entity_id.clone(), slot.clone());
            let from_order = from_order(conn, record)?;
            let entry = best_from.entry(key).or_insert(from_order);
            if from_order > *entry {
                *entry = from_order;
            }
        }
    }
    let mut result = Vec::with_capacity(rows.len());
    for record in rows {
        match &record.slot {
            None => result.push(record),
            Some(slot) => {
                let key = (record.entity_id.clone(), slot.clone());
                if best_from[&key] == from_order(conn, &record)? {
                    result.push(record);
                }
            }
        }
    }
    Ok(result)
}

fn from_order(conn: &Connection, record: &FactRecord) -> AppResult<i64> {
    match &record.from_chapter_id {
        Some(id) => range::chapter_order(conn, id),
        None => Ok(0),
    }
}

/// 关闭同实体同 slot、在当前章仍有效的旧记录：
/// 前一章存在时关在前一章；当前章是第一章时关在当前章本身（读取时取 from 最大者）。
fn close_replaced(
    conn: &Connection,
    book_id: &str,
    current_chapter_id: &str,
    entity_id: Option<&str>,
    slot: &str,
    exclude_id: &str,
    now: &str,
) -> AppResult<()> {
    let current_order = range::chapter_order(conn, current_chapter_id)?;
    let previous = range::chapter_id_at_order(conn, book_id, current_order - 1)?;
    let rows = list_facts(conn, book_id)?;
    for old in rows {
        if old.id == exclude_id
            || old.slot.as_deref() != Some(slot)
            || old.entity_id.as_deref() != entity_id
        {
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
            "UPDATE codex_fact SET to_chapter_id = ?2, updated_at = ?3 WHERE id = ?1",
            params![old.id, to_id, now],
        )?;
    }
    Ok(())
}
