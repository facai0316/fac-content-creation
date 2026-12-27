//! store：SQLite 连接、PRAGMA 与版本化迁移。
//!
//! 选型见 README：rusqlite（bundled）+ 手写迁移清单，不引入 ORM / 异步查询层。

pub mod book;
pub mod chapter;
pub mod codex;
pub mod draft;
pub mod migrations;
pub mod model;
pub mod prose_run;
pub mod provider;
pub mod settings;
pub mod usage;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::Connection;

use crate::shared::error::{AppError, AppResult};

pub struct Store {
    conn: Mutex<Connection>,
    path: Option<PathBuf>,
}

impl Store {
    /// 打开磁盘数据库：确保目录存在、开启 WAL、执行迁移。
    pub fn open(path: impl AsRef<Path>) -> AppResult<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                AppError::Internal(format!("无法创建数据目录 {}: {e}", parent.display()))
            })?;
        }
        let mut conn = Connection::open(&path)?;
        configure(&conn, true)?;
        migrations::migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            path: Some(path),
        })
    }

    /// 测试用内存库：SQLite 内存库不支持 WAL，其余配置一致。
    pub fn open_in_memory() -> AppResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        configure(&conn, false)?;
        migrations::migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            path: None,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn with_conn<T>(&self, f: impl FnOnce(&Connection) -> AppResult<T>) -> AppResult<T> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| AppError::Internal("数据库连接锁已损坏".to_string()))?;
        f(&guard)
    }
}

fn configure(conn: &Connection, is_file: bool) -> AppResult<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
    if is_file {
        // WAL 让读写并存，避免长生成任务时锁住整个库。
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(AppError::Internal(format!(
                "WAL 开启失败，当前模式：{mode}"
            )));
        }
        conn.execute_batch("PRAGMA synchronous = NORMAL;")?;
    }
    Ok(())
}
