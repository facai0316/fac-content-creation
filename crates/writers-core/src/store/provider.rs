//! provider 表的读写。只存配置与密钥引用，绝不存明文 Key。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct ProviderRecord {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub api_key_ref: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

const COLUMNS: &str = "id, name, kind, base_url, api_key_ref, created_at, updated_at";

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProviderRecord> {
    Ok(ProviderRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: row.get(2)?,
        base_url: row.get(3)?,
        api_key_ref: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

pub fn list(conn: &Connection) -> AppResult<Vec<ProviderRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM provider ORDER BY created_at ASC"
    ))?;
    let rows = stmt
        .query_map([], map_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find(conn: &Connection, id: &str) -> AppResult<Option<ProviderRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM provider WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_row).optional()?)
}

pub fn insert(conn: &Connection, record: &ProviderRecord) -> AppResult<()> {
    conn.execute(
        "INSERT INTO provider (id, name, kind, base_url, api_key_ref, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            record.id,
            record.name,
            record.kind,
            record.base_url,
            record.api_key_ref,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update(conn: &Connection, record: &ProviderRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE provider
            SET name = ?2, kind = ?3, base_url = ?4, api_key_ref = ?5, updated_at = ?6
          WHERE id = ?1",
        params![
            record.id,
            record.name,
            record.kind,
            record.base_url,
            record.api_key_ref,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM provider WHERE id = ?1", params![id])?)
}
