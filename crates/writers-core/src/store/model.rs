//! model 表的读写。一个 provider 一对多 model。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct ModelRecord {
    pub id: String,
    pub provider_id: String,
    pub name: String,
    pub display_name: String,
    pub context_window: i64,
    pub temperature: f64,
    pub is_default: bool,
    pub created_at: String,
    pub updated_at: String,
}

const COLUMNS: &str = "id, provider_id, name, display_name, context_window, temperature, is_default, created_at, updated_at";

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ModelRecord> {
    Ok(ModelRecord {
        id: row.get(0)?,
        provider_id: row.get(1)?,
        name: row.get(2)?,
        display_name: row.get(3)?,
        context_window: row.get(4)?,
        temperature: row.get(5)?,
        is_default: row.get::<_, i64>(6)? != 0,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

pub fn list_all(conn: &Connection) -> AppResult<Vec<ModelRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM model ORDER BY provider_id ASC, created_at ASC"
    ))?;
    let rows = stmt
        .query_map([], map_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find(conn: &Connection, id: &str) -> AppResult<Option<ModelRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM model WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_row).optional()?)
}

pub fn insert(conn: &Connection, record: &ModelRecord) -> AppResult<()> {
    conn.execute(
        "INSERT INTO model
            (id, provider_id, name, display_name, context_window, temperature, is_default, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            record.id,
            record.provider_id,
            record.name,
            record.display_name,
            record.context_window,
            record.temperature,
            i64::from(record.is_default),
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update(conn: &Connection, record: &ModelRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE model
            SET provider_id = ?2, name = ?3, display_name = ?4, context_window = ?5,
                temperature = ?6, is_default = ?7, updated_at = ?8
          WHERE id = ?1",
        params![
            record.id,
            record.provider_id,
            record.name,
            record.display_name,
            record.context_window,
            record.temperature,
            i64::from(record.is_default),
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM model WHERE id = ?1", params![id])?)
}

pub fn clear_default(conn: &Connection, provider_id: &str, except_id: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE model SET is_default = 0 WHERE provider_id = ?1 AND id <> ?2",
        params![provider_id, except_id],
    )?;
    Ok(())
}

pub fn set_default(conn: &Connection, id: &str) -> AppResult<()> {
    conn.execute("UPDATE model SET is_default = 1 WHERE id = ?1", params![id])?;
    Ok(())
}
