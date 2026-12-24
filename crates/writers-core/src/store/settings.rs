//! app_settings 表的读写：应用级键值配置。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

pub fn get(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    let mut stmt = conn.prepare("SELECT value FROM app_settings WHERE key = ?1")?;
    Ok(stmt.query_row(params![key], |row| row.get(0)).optional()?)
}

/// upsert；`value` 为 None 时删除该键。
pub fn set(conn: &Connection, key: &str, value: Option<&str>) -> AppResult<()> {
    match value {
        Some(value) => {
            conn.execute(
                "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
        }
        None => {
            conn.execute("DELETE FROM app_settings WHERE key = ?1", params![key])?;
        }
    }
    Ok(())
}

/// 清除所有引用给定值的配置项（模型被删时同步清掉槽位引用）。
pub fn remove_by_value(conn: &Connection, value: &str) -> AppResult<()> {
    conn.execute(
        "DELETE FROM app_settings WHERE value = ?1",
        params![value],
    )?;
    Ok(())
}
