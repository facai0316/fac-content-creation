//! export：上传前的干净快照导出与完整性校验。

use std::path::Path;

use rusqlite::Connection;
use sha2::{Digest, Sha256};

use crate::shared::error::{AppError, AppResult};

/// `VACUUM INTO` 导出干净快照（不含 WAL），对导出文件做 integrity_check。
pub fn export_snapshot(conn: &Connection, out_path: &Path) -> AppResult<()> {
    conn.execute(
        "VACUUM INTO ?1",
        rusqlite::params![out_path.display().to_string()],
    )?;
    check_integrity(out_path)
}

/// 对库文件做完整性校验；损坏（含非 SQLite 文件）时拒绝上传/合并。
pub fn check_integrity(path: &Path) -> AppResult<()> {
    let conn = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let result: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| {
            AppError::Internal(format!("数据库完整性校验失败：{error}"))
        })?;
    if result != "ok" {
        return Err(AppError::Internal(format!(
            "数据库完整性校验失败：{result}"
        )));
    }
    Ok(())
}

/// 远端 schema 版本必须与本地一致：远端更新提示升级 App，远端更旧拒绝合并。
pub fn check_schema_version(path: &Path, local_version: i32) -> AppResult<i32> {
    let conn = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > local_version {
        return Err(AppError::Internal(
            "远端数据由更新版本的应用写入，请先升级 App 再同步".to_string(),
        ));
    }
    if version < local_version {
        return Err(AppError::Internal(
            "远端数据由旧版本的应用写入，请在旧设备升级 App 后重新同步".to_string(),
        ));
    }
    Ok(version)
}

pub fn sha256_of_file(path: &Path) -> AppResult<String> {
    let bytes = std::fs::read(path)
        .map_err(|error| AppError::Internal(format!("快照读取失败：{error}")))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(format!("{:x}", hasher.finalize()))
}
