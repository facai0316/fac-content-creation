//! merge：远端库 ATTACH 后的行级合并（LWW upsert + 墓碑应用 + 正文冲突收集）。
//!
//! 全部 SQL 由 tables.rs 的注册列驱动生成，单事务执行：
//! 1. 清理陈旧本地墓碑（墓碑早于活行视为死墓碑）
//! 2. 远端墓碑并入本地墓碑表；墓碑赢的本地行删除（触发器自动补本地墓碑）
//! 3. 本地缺失的远端行拉取（被本地更新的墓碑压住的行除外）
//! 4. 正文表（chapter / draft）冲突收集：基线双侧皆改且内容不同（无基线则同 id 内容不同）
//! 5. 其余行 LWW：远端 updated_at 新则覆盖本地，冲突行跳过保留本地等待裁决
//!
//! 时间比较一律 `julianday()`（RFC3339 可直接解析），禁用字典序；
//! 空/非法时间戳 COALESCE 为 0（视为最旧），避免 NULL 比较让新数据永远落不下来。

use std::path::Path;

use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use super::tables::{self, TableSpec};
use crate::shared::error::AppResult;

/// 冲突清单里的一条：表、行 id、人类可读名、合并时抓取的远端整行。
#[derive(Debug, Clone)]
pub struct SyncConflict {
    pub table: String,
    pub row_id: String,
    pub label: String,
    /// 远端整行（列名 → 值），「用服务上的」裁决时就地覆盖本地。
    pub remote_row: Value,
}

/// 一次合并的结果：处理了哪些表、收集到的冲突、应用的墓碑数。
#[derive(Debug, Clone, Default)]
pub struct SyncReport {
    pub merged_tables: usize,
    pub conflicts: Vec<SyncConflict>,
    pub tombstones_applied: usize,
}

fn q(name: &str) -> String {
    format!("\"{name}\"")
}

fn column_list(spec: &TableSpec) -> String {
    spec.columns.iter().map(|c| q(c)).collect::<Vec<_>>().join(", ")
}

fn remote_column_list(spec: &TableSpec, prefix: &str) -> String {
    spec.columns
        .iter()
        .map(|c| format!("{prefix}.{}", q(c)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// app_settings 的 key 白名单过滤片段（column 需是带限定符的 SQL 片段）；其他表为空串。
fn key_filter(spec: &TableSpec, qualified_column: &str) -> String {
    if spec.name != "app_settings" {
        return String::new();
    }
    let keys = tables::APP_SETTINGS_SYNC_KEYS
        .iter()
        .map(|key| format!("'{key}'"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(" AND {qualified_column} IN ({keys})")
}

/// 合并远端库进本地连接。远端库文件由调用方完成校验后传路径进来。
///
/// `keep_local`：已裁决「用本地的」行（表, 行 id）——在冲突收集与 LWW 中一并排除，
/// 防止重走合并时被远端旧版本覆盖回用户的裁决。
pub fn merge_remote(
    conn: &Connection,
    remote_path: &Path,
    baseline: Option<&str>,
    keep_local: &[(String, String)],
) -> AppResult<SyncReport> {
    let attach_path = remote_path.display().to_string().replace('\'', "''");
    // 上次同步异常退出可能残留 attach，先尽力摘掉再挂。
    let _ = conn.execute_batch("DETACH DATABASE remote;");
    conn.execute_batch(&format!("ATTACH DATABASE '{attach_path}' AS remote;"))?;

    let result = merge_attached(conn, baseline, keep_local);
    let _ = conn.execute_batch("DETACH DATABASE remote;");
    result
}

fn merge_attached(
    conn: &Connection,
    baseline: Option<&str>,
    keep_local: &[(String, String)],
) -> AppResult<SyncReport> {
    let tx = conn.unchecked_transaction()?;
    // 合并顺序无法严格满足外键拓扑（如远端删书、本地给该书加章），统一推迟到提交时校验。
    tx.execute_batch("PRAGMA defer_foreign_keys = ON;")?;
    tx.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS sync_conflict (
            table_name TEXT NOT NULL,
            row_id     TEXT NOT NULL,
            label      TEXT NOT NULL DEFAULT ''
        );
        DELETE FROM temp.sync_conflict;
        CREATE TEMP TABLE IF NOT EXISTS sync_keep_local (
            table_name TEXT NOT NULL,
            row_id     TEXT NOT NULL
        );
        DELETE FROM temp.sync_keep_local;",
    )?;
    for (table, row_id) in keep_local {
        tx.execute(
            "INSERT INTO temp.sync_keep_local (table_name, row_id) VALUES (?1, ?2)",
            rusqlite::params![table, row_id],
        )?;
    }

    let mut report = SyncReport::default();

    for spec in tables::TABLES {
        let table = q(spec.name);
        let pk = q(spec.pk);
        let tc = q(spec.time_column);
        let cols = column_list(spec);
        let remote_cols = remote_column_list(spec, "r");
        // SET 列表：目标列 = r.列（不含主键）。
        let set_list = spec
            .columns
            .iter()
            .filter(|column| **column != spec.pk)
            .map(|column| format!("{} = r.{}", q(column), q(column)))
            .collect::<Vec<_>>()
            .join(", ");
        let newer = format!(
            "COALESCE(julianday(r.{tc}), 0) > COALESCE(julianday(l.{tc}), 0)"
        );

        // 1. 清死墓碑：墓碑早于活行 updated_at 的，视为行已重生的残留。
        tx.execute(
            &format!(
                "DELETE FROM main.sync_tombstone
                  WHERE table_name = '{name}'
                    AND EXISTS (
                        SELECT 1 FROM main.{table} l
                         WHERE l.{pk} = main.sync_tombstone.row_id
                           AND COALESCE(julianday(l.{tc}), 0)
                             > COALESCE(julianday(main.sync_tombstone.deleted_at), 0)
                    )",
                name = spec.name,
            ),
            [],
        )?;

        // 2. 远端墓碑并入本地墓碑表（只收白名单表；app_settings 只收白名单 key）。
        let table_names = tables::TABLES
            .iter()
            .map(|spec| format!("'{}'", spec.name))
            .collect::<Vec<_>>()
            .join(", ");
        report.tombstones_applied += tx.execute(
            &format!(
                "INSERT OR IGNORE INTO main.sync_tombstone (table_name, row_id, deleted_at)
                 SELECT r.table_name, r.row_id, r.deleted_at
                   FROM remote.sync_tombstone r
                  WHERE r.table_name IN ({table_names})
                    AND (r.table_name != 'app_settings' OR r.row_id IN ({}))",
                tables::APP_SETTINGS_SYNC_KEYS
                    .iter()
                    .map(|key| format!("'{key}'"))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            [],
        )?;

        // 3. 墓碑赢的本地行删除（本地行晚于远端删除时刻的幸存，随后上传自然复活到远端）。
        report.tombstones_applied += tx.execute(
            &format!(
                "DELETE FROM main.{table}
                  WHERE EXISTS (
                      SELECT 1 FROM remote.sync_tombstone rt
                       WHERE rt.table_name = '{name}'
                         AND rt.row_id = main.{table}.{pk}
                         AND COALESCE(julianday(rt.deleted_at), 0)
                           >= COALESCE(julianday(main.{table}.{tc}), 0)
                  ){key_filter_row}",
                name = spec.name,
                key_filter_row = key_filter(spec, &format!("main.{table}.{pk}")),
            ),
            [],
        )?;

        // 4. 本地缺失的行拉取（被本地更新的墓碑压住的不拉，避免删掉的数据复活）。
        tx.execute(
            &format!(
                "INSERT INTO main.{table} ({cols})
                 SELECT {remote_cols}
                   FROM remote.{table} r
                  WHERE NOT EXISTS (
                            SELECT 1 FROM main.{table} l WHERE l.{pk} = r.{pk}
                        )
                    AND NOT EXISTS (
                            SELECT 1 FROM main.sync_tombstone t
                             WHERE t.table_name = '{name}'
                               AND t.row_id = r.{pk}
                               AND COALESCE(julianday(t.deleted_at), 0)
                                 >= COALESCE(julianday(r.{tc}), 0)
                        ){key_filter_pk}",
                name = spec.name,
                key_filter_pk = key_filter(spec, &format!("r.{pk}")),
            ),
            [],
        )?;

        // 5. 正文表冲突收集：基线双侧皆改且内容不同；无基线（首次同步）同 id 内容不同即冲突。
        // 已裁决「用本地的」行排除，不再重复弹给用户。
        if spec.conflict_to_user {
            let both_changed = match baseline {
                Some(_) => format!(
                    "COALESCE(julianday(l.{tc}), 0) > julianday(?1)
                     AND COALESCE(julianday(r.{tc}), 0) > julianday(?1)"
                ),
                None => "1 = 1".to_string(),
            };
            let content_differ = spec
                .content_columns()
                .iter()
                .map(|column| format!("l.{} IS NOT r.{}", q(column), q(column)))
                .collect::<Vec<_>>()
                .join(" OR ");
            let label = spec.label_column.map(q).unwrap_or_else(|| "''".to_string());
            tx.execute(
                &format!(
                    "INSERT INTO temp.sync_conflict (table_name, row_id, label)
                     SELECT '{name}', l.{pk}, l.{label}
                       FROM main.{table} l
                       JOIN remote.{table} r ON l.{pk} = r.{pk}
                      WHERE {both_changed}
                        AND ({content_differ})
                        AND NOT EXISTS (
                            SELECT 1 FROM temp.sync_keep_local k
                             WHERE k.table_name = '{name}' AND k.row_id = l.{pk}
                        )",
                    name = spec.name,
                ),
                rusqlite::params_from_iter(baseline.iter()),
            )?;
        }

        // 6. LWW 覆盖：远端时间列更新则整行拉平；冲突行与已裁决「用本地的」行跳过。
        let exclude_conflicts = if spec.conflict_to_user {
            format!(
                " AND l.{pk} NOT IN (SELECT row_id FROM temp.sync_conflict WHERE table_name = '{name}')",
                name = spec.name
            )
        } else {
            String::new()
        };
        tx.execute(
            &format!(
                "UPDATE main.{table} AS l
                    SET {set_list}
                   FROM remote.{table} AS r
                  WHERE l.{pk} = r.{pk}
                    AND {newer}{key_filter_l}{exclude_conflicts}
                    AND NOT EXISTS (
                        SELECT 1 FROM temp.sync_keep_local k
                         WHERE k.table_name = '{name}' AND k.row_id = l.{pk}
                    )",
                name = spec.name,
                key_filter_l = key_filter(spec, &format!("l.{pk}")),
            ),
            [],
        )?;

        report.merged_tables += 1;
    }

    // 冲突行抓取远端整行快照，供「用服务上的」裁决时就地覆盖本地。
    let mut conflicts = Vec::new();
    {
        let mut stmt = tx.prepare("SELECT table_name, row_id, label FROM temp.sync_conflict")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (table, row_id, label) in rows {
            let spec = tables::TABLES
                .iter()
                .find(|spec| spec.name == table)
                .expect("冲突表必在白名单");
            let remote_row = fetch_remote_row(&tx, spec, &row_id)?;
            conflicts.push(SyncConflict {
                table,
                row_id,
                label,
                remote_row,
            });
        }
    }
    report.conflicts = conflicts;

    tx.commit()?;
    Ok(report)
}

/// SQLite 值 ↔ JSON 值手动转换：rusqlite 的 serde_json feature 会把 TEXT 列当
/// JSON 字符串解析/序列化，对普通文本列不适用，必须走 types::Value 中转。
pub(crate) fn sql_to_json(value: rusqlite::types::Value) -> Value {
    match value {
        rusqlite::types::Value::Null => Value::Null,
        rusqlite::types::Value::Integer(number) => Value::from(number),
        rusqlite::types::Value::Real(number) => Value::from(number),
        rusqlite::types::Value::Text(text) => Value::from(text),
        rusqlite::types::Value::Blob(bytes) => {
            Value::from(String::from_utf8_lossy(&bytes).to_string())
        }
    }
}

pub(crate) fn json_to_sql(value: &Value) -> rusqlite::types::Value {
    match value {
        Value::Null => rusqlite::types::Value::Null,
        Value::Bool(flag) => rusqlite::types::Value::Integer(i64::from(*flag)),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                rusqlite::types::Value::Integer(integer)
            } else {
                rusqlite::types::Value::Real(number.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(text) => rusqlite::types::Value::Text(text.clone()),
        Value::Array(_) | Value::Object(_) => rusqlite::types::Value::Text(value.to_string()),
    }
}

/// 按主键抓远端整行（列名 → 值）；行已被墓碑清掉时返回空对象。
fn fetch_remote_row(conn: &Connection, spec: &TableSpec, row_id: &str) -> AppResult<Value> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {} FROM remote.{} WHERE {} = ?1",
        column_list(spec),
        q(spec.name),
        q(spec.pk)
    ))?;
    let columns = spec.columns.to_vec();
    let row = stmt
        .query_row(rusqlite::params![row_id], |row| {
            let mut map = serde_json::Map::new();
            for (index, column) in columns.iter().enumerate() {
                let value: rusqlite::types::Value = row.get(index)?;
                map.insert((*column).to_string(), sql_to_json(value));
            }
            Ok(Value::Object(map))
        })
        .optional()?;
    Ok(row.unwrap_or_else(|| Value::Object(serde_json::Map::new())))
}
