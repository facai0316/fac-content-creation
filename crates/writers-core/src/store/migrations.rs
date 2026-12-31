//! 版本化迁移：SQL 落在 `migrations/` 下，按 `PRAGMA user_version` 递增执行。

use rusqlite::Connection;

use crate::shared::error::{AppError, AppResult};

pub struct Migration {
    pub version: i32,
    pub name: &'static str,
    pub sql: &'static str,
}

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "init",
        sql: include_str!("../../migrations/0001_init.sql"),
    },
    Migration {
        version: 2,
        name: "usage",
        sql: include_str!("../../migrations/0002_usage.sql"),
    },
    Migration {
        version: 3,
        name: "codex",
        sql: include_str!("../../migrations/0003_codex.sql"),
    },
    Migration {
        version: 4,
        name: "secret",
        sql: include_str!("../../migrations/0004_secret.sql"),
    },
    Migration {
        version: 5,
        name: "entry_chapter",
        sql: include_str!("../../migrations/0005_entry_chapter.sql"),
    },
    Migration {
        version: 6,
        name: "app_settings",
        sql: include_str!("../../migrations/0006_app_settings.sql"),
    },
    Migration {
        version: 7,
        name: "codex_ledger",
        sql: include_str!("../../migrations/0007_codex_ledger.sql"),
    },
    Migration {
        version: 8,
        name: "writeback",
        sql: include_str!("../../migrations/0008_writeback.sql"),
    },
    Migration {
        version: 9,
        name: "metrics",
        sql: include_str!("../../migrations/0009_metrics.sql"),
    },
    Migration {
        version: 10,
        name: "draft",
        sql: include_str!("../../migrations/0010_draft.sql"),
    },
    Migration {
        version: 11,
        name: "draft_title",
        sql: include_str!("../../migrations/0011_draft_title.sql"),
    },
    Migration {
        version: 12,
        name: "prose_pipeline",
        sql: include_str!("../../migrations/0012_prose_pipeline.sql"),
    },
    Migration {
        version: 13,
        name: "drop_omni_slot",
        sql: include_str!("../../migrations/0013_drop_omni_slot.sql"),
    },
    Migration {
        version: 14,
        name: "agent_messages",
        sql: include_str!("../../migrations/0014_agent_messages.sql"),
    },
    Migration {
        version: 15,
        name: "timeline_planted",
        sql: include_str!("../../migrations/0015_timeline_planted.sql"),
    },
    Migration {
        version: 16,
        name: "sync_foundation",
        sql: include_str!("../../migrations/0016_sync_foundation.sql"),
    },
];

pub fn current_version(conn: &Connection) -> AppResult<i32> {
    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

/// 逐条应用未执行的迁移；每条迁移在独立事务里完成，失败即回滚。
pub fn migrate(conn: &mut Connection) -> AppResult<i32> {
    let mut version = current_version(conn)?;
    let pending: Vec<&Migration> = MIGRATIONS
        .iter()
        .filter(|migration| migration.version > version)
        .collect();

    for migration in pending {
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql).map_err(|error| {
            AppError::Internal(format!("迁移 {} 执行失败：{error}", migration.name))
        })?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", migration.version))?;
        tx.commit()?;
        version = migration.version;
    }
    Ok(version)
}
