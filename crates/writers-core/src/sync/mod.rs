//! sync：数据同步编排（plan.md 合并流程 1~5）。
//!
//! 服务器是哑文件柜，全部复杂度在本端：GET 下载远端库 → ATTACH 合并（LWW + 墓碑 +
//! 正文冲突收集）→ 无冲突则 VACUUM INTO 导出干净快照后 PUT（If-Match CAS）。
//! 409 表示另一台设备刚传过，回到下载重走，上限 3 轮。
//! 正文冲突不打断合并（LWW 部分已生效），但不上传；冲突进待决清单等作者裁决。

pub mod export;
pub mod merge;
pub mod remote;
pub mod tables;

use std::path::PathBuf;

use rusqlite::Connection;

use crate::shared::dto::{
    SyncConflictDto, SyncDecisionAction, SyncDecisionInput, SyncState, SyncStatusDto,
    SyncStatusInfoDto,
};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::{settings, Store};

pub const SETTING_REMOTE_URL: &str = "sync_remote_url";
pub const SETTING_TOKEN: &str = "sync_token";
pub const SETTING_LAST_SYNCED: &str = "sync_last_synced_at";
pub const SETTING_PENDING: &str = "sync_pending_conflicts";
/// 已裁决「用本地的」行（[表, 行 id] 数组）：合并时排除冲突收集与 LWW，
/// 上传成功后清除。
pub const SETTING_KEEP_LOCAL: &str = "sync_keep_local";

/// 上传被 409 拒后的重走轮数上限。
const MAX_UPLOAD_ROUNDS: usize = 3;

// ---------- 编排入口 ----------

/// 手动同步：待决冲突存在时直接返回清单不上传（幂等）。
pub fn run(store: &Store) -> AppResult<SyncStatusDto> {
    let agent = remote::build_agent();
    let config = store.with_conn(read_remote_config)?;
    let pending = store.with_conn(read_pending)?;
    if !pending.is_empty() {
        return Ok(conflict_status(store, pending));
    }
    let baseline = store.with_conn(|conn| settings::get(conn, SETTING_LAST_SYNCED))?;
    let keep_local = store.with_conn(read_keep_local)?;

    for _ in 0..MAX_UPLOAD_ROUNDS {
        let (etag, report) =
            fetch_and_merge(store, &agent, &config, baseline.as_deref(), &keep_local)?;
        if !report.conflicts.is_empty() {
            let conflicts: Vec<SyncConflictDto> = report.conflicts.iter().map(to_dto).collect();
            store.with_conn(|conn| save_pending(conn, &conflicts))?;
            return Ok(conflict_status(store, conflicts));
        }
        // 无冲突：先记基线再上传（409 重走时不会再误判这批行冲突）。
        store.with_conn(|conn| settings::set(conn, SETTING_LAST_SYNCED, Some(&now_iso())))?;
        match upload_round(store, &agent, &config, etag.as_deref())? {
            remote::UploadOutcome::Uploaded => {
                store.with_conn(clear_keep_local)?;
                return Ok(SyncStatusDto {
                    state: SyncState::Synced,
                    conflicts: Vec::new(),
                    last_synced_at: store
                        .with_conn(|conn| settings::get(conn, SETTING_LAST_SYNCED))?,
                });
            }
            remote::UploadOutcome::Conflict => continue,
        }
    }
    Err(AppError::Network(
        "连续多次上传都被其他设备抢先，请稍后重试同步".to_string(),
    ))
}

/// 应用冲突裁决；全部裁决完（skip 视为待决保留）后走合并 + 上传。
pub fn resolve(store: &Store, decisions: &[SyncDecisionInput]) -> AppResult<SyncStatusDto> {
    let agent = remote::build_agent();
    let config = store.with_conn(read_remote_config)?;
    let pending = store.with_conn(read_pending)?;
    let mut keep_local = store.with_conn(read_keep_local)?;
    let mut remaining = Vec::new();
    for item in pending {
        let action = decisions
            .iter()
            .find(|decision| decision.table == item.table && decision.row_id == item.row_id)
            .map(|decision| decision.action);
        match action {
            Some(SyncDecisionAction::UseRemote) => {
                // 本地行就地覆盖为远端快照，时间列也拉平，后续 LWW 不再动它。
                apply_remote_row(store, &item)?;
            }
            Some(SyncDecisionAction::UseLocal) => {
                // 本地不动；登记后所有合并都不再动它，上传时自然覆盖远端。
                keep_local.push((item.table.clone(), item.row_id.clone()));
            }
            Some(SyncDecisionAction::Skip) | None => remaining.push(item),
        }
    }
    if !remaining.is_empty() {
        store.with_conn(|conn| save_pending(conn, &remaining))?;
        store.with_conn(|conn| save_keep_local(conn, &keep_local))?;
        return Ok(conflict_status(store, remaining));
    }

    // 清单清空：沿用现有基线重走一轮合并（已裁决「用本地的」行由 keep_local 保护），
    // 无新冲突则记基线并上传。
    let baseline = store.with_conn(|conn| settings::get(conn, SETTING_LAST_SYNCED))?;
    for _ in 0..MAX_UPLOAD_ROUNDS {
        let (etag, report) =
            fetch_and_merge(store, &agent, &config, baseline.as_deref(), &keep_local)?;
        if !report.conflicts.is_empty() {
            let conflicts: Vec<SyncConflictDto> = report.conflicts.iter().map(to_dto).collect();
            store.with_conn(|conn| save_pending(conn, &conflicts))?;
            store.with_conn(|conn| save_keep_local(conn, &keep_local))?;
            return Ok(conflict_status(store, conflicts));
        }
        store.with_conn(|conn| settings::set(conn, SETTING_LAST_SYNCED, Some(&now_iso())))?;
        match upload_round(store, &agent, &config, etag.as_deref())? {
            remote::UploadOutcome::Uploaded => {
                store.with_conn(clear_keep_local)?;
                return Ok(SyncStatusDto {
                    state: SyncState::Synced,
                    conflicts: Vec::new(),
                    last_synced_at: store
                        .with_conn(|conn| settings::get(conn, SETTING_LAST_SYNCED))?,
                });
            }
            remote::UploadOutcome::Conflict => continue,
        }
    }
    Err(AppError::Network(
        "连续多次上传都被其他设备抢先，请稍后重试同步".to_string(),
    ))
}

/// 同步页静态状态。
pub fn status(store: &Store) -> AppResult<SyncStatusInfoDto> {
    store.with_conn(|conn| {
        Ok(SyncStatusInfoDto {
            remote_url_configured: settings::get(conn, SETTING_REMOTE_URL)?.is_some(),
            last_synced_at: settings::get(conn, SETTING_LAST_SYNCED)?,
            pending_conflicts: read_pending(conn)?,
        })
    })
}

// ---------- 下载与合并 ----------

/// GET 远端库 → 校验（integrity_check + schema 版本）→ ATTACH 合并。
/// 服务器还没有文件（首次同步）时返回空报告，直接进入上传。
fn fetch_and_merge(
    store: &Store,
    agent: &ureq::Agent,
    config: &remote::RemoteConfig,
    baseline: Option<&str>,
    keep_local: &[(String, String)],
) -> AppResult<(Option<String>, merge::SyncReport)> {
    let fetched = remote::fetch(agent, config)?;
    let Some(fetched) = fetched else {
        return Ok((None, merge::SyncReport::default()));
    };
    let remote_path = temp_db_path("remote");
    std::fs::write(&remote_path, &fetched.bytes)
        .map_err(|error| AppError::Internal(format!("远端库暂存失败：{error}")))?;
    let result = (|| {
        export::check_integrity(&remote_path)?;
        let local_version: i32 = store.with_conn(|conn| {
            let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
            Ok(version)
        })?;
        export::check_schema_version(&remote_path, local_version)?;
        let report = store.with_conn(|conn| {
            merge::merge_remote(conn, &remote_path, baseline, keep_local)
        })?;
        Ok((fetched.etag, report))
    })();
    let _ = std::fs::remove_file(&remote_path);
    result
}

// ---------- 导出与上传 ----------

/// VACUUM INTO 导出干净快照（不含 WAL）→ integrity_check → PUT（If-Match 带下载时 ETag）。
fn upload_round(
    store: &Store,
    agent: &ureq::Agent,
    config: &remote::RemoteConfig,
    etag: Option<&str>,
) -> AppResult<remote::UploadOutcome> {
    let export_path = temp_db_path("export");
    let result = (|| {
        store.with_conn(|conn| export::export_snapshot(conn, &export_path))?;
        let digest = export::sha256_of_file(&export_path)?;
        tracing::debug!(digest, "同步快照导出完成");
        let body = std::fs::read(&export_path)
            .map_err(|error| AppError::Internal(format!("快照读取失败：{error}")))?;
        remote::upload(agent, config, etag, body)
    })();
    let _ = std::fs::remove_file(&export_path);
    result
}

// ---------- 待决冲突 ----------

fn conflict_status(store: &Store, conflicts: Vec<SyncConflictDto>) -> SyncStatusDto {
    SyncStatusDto {
        state: SyncState::Conflict,
        conflicts,
        last_synced_at: store
            .with_conn(|conn| settings::get(conn, SETTING_LAST_SYNCED))
            .unwrap_or(None),
    }
}

fn read_pending(conn: &Connection) -> AppResult<Vec<SyncConflictDto>> {
    let Some(raw) = settings::get(conn, SETTING_PENDING)? else {
        return Ok(Vec::new());
    };
    Ok(serde_json::from_str(&raw).unwrap_or_default())
}

/// 已裁决「用本地的」行清单；损坏/缺省按空处理。
fn read_keep_local(conn: &Connection) -> AppResult<Vec<(String, String)>> {
    let Some(raw) = settings::get(conn, SETTING_KEEP_LOCAL)? else {
        return Ok(Vec::new());
    };
    Ok(serde_json::from_str(&raw).unwrap_or_default())
}

fn save_keep_local(conn: &Connection, keep_local: &[(String, String)]) -> AppResult<()> {
    let json = serde_json::to_string(keep_local)
        .map_err(|error| AppError::Internal(format!("keep_local 序列化失败：{error}")))?;
    settings::set(conn, SETTING_KEEP_LOCAL, Some(&json))
}

fn clear_keep_local(conn: &Connection) -> AppResult<()> {
    settings::set(conn, SETTING_KEEP_LOCAL, None)
}

fn save_pending(conn: &Connection, conflicts: &[SyncConflictDto]) -> AppResult<()> {
    let json = serde_json::to_string(conflicts)
        .map_err(|error| AppError::Internal(format!("待决冲突序列化失败：{error}")))?;
    settings::set(conn, SETTING_PENDING, Some(&json))
}

fn to_dto(conflict: &merge::SyncConflict) -> SyncConflictDto {
    SyncConflictDto {
        table: conflict.table.clone(),
        row_id: conflict.row_id.clone(),
        label: conflict.label.clone(),
        remote_row: conflict.remote_row.clone(),
    }
}

/// 「用服务上的」裁决：把合并时抓取的远端整行就地覆盖本地行。
fn apply_remote_row(store: &Store, conflict: &SyncConflictDto) -> AppResult<()> {
    let Some(remote_row) = conflict.remote_row.as_object() else {
        return Err(AppError::Internal(format!(
            "冲突 {}:{} 缺少远端行快照",
            conflict.table, conflict.row_id
        )));
    };
    let spec = tables::TABLES
        .iter()
        .find(|spec| spec.name == conflict.table)
        .ok_or_else(|| AppError::Validation(format!("未知同步表：{}", conflict.table)))?;
    let set_columns: Vec<&str> = spec
        .columns
        .iter()
        .copied()
        .filter(|column| *column != spec.pk)
        .collect();
    let set_list = set_columns
        .iter()
        .map(|column| format!("\"{column}\" = ?"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "UPDATE \"{}\" SET {set_list} WHERE \"{}\" = ?",
        spec.name, spec.pk
    );
    store.with_conn(|conn| {
        let mut params: Vec<rusqlite::types::Value> = set_columns
            .iter()
            .map(|column| {
                merge::json_to_sql(
                    remote_row
                        .get(*column)
                        .unwrap_or(&serde_json::Value::Null),
                )
            })
            .collect();
        params.push(rusqlite::types::Value::Text(conflict.row_id.clone()));
        conn.execute(&sql, rusqlite::params_from_iter(params))?;
        Ok(())
    })
}

// ---------- 杂项 ----------

fn read_remote_config(conn: &Connection) -> AppResult<remote::RemoteConfig> {
    let url = settings::get(conn, SETTING_REMOTE_URL)?.ok_or_else(|| {
        AppError::Validation("尚未配置同步服务器地址，请先在同步页填写".to_string())
    })?;
    let token = settings::get(conn, SETTING_TOKEN)?.unwrap_or_default();
    Ok(remote::RemoteConfig { url, token })
}

fn temp_db_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "writers-sync-{tag}-{}.db",
        uuid::Uuid::new_v4()
    ))
}
