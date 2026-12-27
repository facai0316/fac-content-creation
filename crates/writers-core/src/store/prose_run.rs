//! prose_runs 表读写：正文流水线运行（ADR 0007）的持久化。
//! card_snapshot / log 以 JSON 文本落库，解析在调用方完成。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;
use crate::shared::now_iso;

#[derive(Debug, Clone)]
pub struct ProseRunRecord {
    pub id: String,
    pub book_id: String,
    pub chapter_id: String,
    /// `daily` / `lazy` / `auto`。
    pub tier: String,
    /// 状态枚举的小写蛇形写法，见 commands::prose::RunState。
    pub state: String,
    /// 当前节拍序号，从 0 起。
    pub beat_index: i64,
    /// 启动时的作战卡快照（JSON），运行期间不受改卡影响。
    pub card_snapshot: String,
    /// 打样原文。
    pub sample_text: Option<String>,
    /// 最近一次入稿的文本，供原位重写与回滚比对。
    pub last_inserted_text: Option<String>,
    /// 决策日志（JSON 数组），只追加。
    pub log: String,
    /// Agent turn 的消息历史（JSON 数组，ADR 0008）：turn 结束时写入，
    /// 下一 turn 恢复上下文。旧数据按空数组兜底。
    pub agent_messages: String,
    pub created_at: String,
    pub updated_at: String,
}

const COLUMNS: &str =
    "id, book_id, chapter_id, tier, state, beat_index, card_snapshot, sample_text, \
     last_inserted_text, log, agent_messages, created_at, updated_at";

pub fn insert_prose_run(conn: &Connection, record: &ProseRunRecord) -> AppResult<()> {
    conn.execute(
        "INSERT INTO prose_runs (
            id, book_id, chapter_id, tier, state, beat_index, card_snapshot,
            sample_text, last_inserted_text, log, agent_messages, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            record.id,
            record.book_id,
            record.chapter_id,
            record.tier,
            record.state,
            record.beat_index,
            record.card_snapshot,
            record.sample_text,
            record.last_inserted_text,
            record.log,
            record.agent_messages,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn find_prose_run(conn: &Connection, id: &str) -> AppResult<Option<ProseRunRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM prose_runs WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_row).optional()?)
}

/// 全量更新；updated_at 在这里统一刷新。
pub fn update_prose_run(conn: &Connection, record: &ProseRunRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE prose_runs SET
            tier = ?2, state = ?3, beat_index = ?4, card_snapshot = ?5,
            sample_text = ?6, last_inserted_text = ?7, log = ?8, agent_messages = ?9,
            created_at = ?10, updated_at = ?11
          WHERE id = ?1",
        params![
            record.id,
            record.tier,
            record.state,
            record.beat_index,
            record.card_snapshot,
            record.sample_text,
            record.last_inserted_text,
            record.log,
            record.agent_messages,
            record.created_at,
            now_iso()
        ],
    )?;
    Ok(())
}

/// 本章全部运行，按创建时间升序。
pub fn list_prose_runs(conn: &Connection, chapter_id: &str) -> AppResult<Vec<ProseRunRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM prose_runs WHERE chapter_id = ?1 ORDER BY created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![chapter_id], map_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// 本章所有未到终态（finished / blocked）的运行，按创建时间升序。
pub fn list_open_prose_runs(conn: &Connection, chapter_id: &str) -> AppResult<Vec<ProseRunRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM prose_runs
          WHERE chapter_id = ?1 AND state != 'finished' AND state != 'blocked'
          ORDER BY created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![chapter_id], map_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// 原位重写运行的来源运行 id：日志第一条 choice 的 payload 带
/// `reviseOfRunId` 即是；普通运行返回 None。
pub fn revise_source_run_id(log: &str) -> Option<String> {
    let entries: Vec<serde_json::Value> = serde_json::from_str(log).unwrap_or_default();
    let first_choice = entries.into_iter().find(|entry| entry["kind"] == "choice")?;
    first_choice["payload"]["reviseOfRunId"]
        .as_str()
        .map(str::to_string)
}

/// 是否原位重写运行。
pub fn is_revise_of_run(log: &str) -> bool {
    revise_source_run_id(log).is_some()
}

/// 本书最近一次带打样的日常档运行的打样原文。
pub fn latest_sample(conn: &Connection, book_id: &str) -> AppResult<Option<String>> {
    let mut stmt = conn.prepare(
        "SELECT sample_text FROM prose_runs
          WHERE book_id = ?1 AND tier = 'daily' AND sample_text IS NOT NULL
          ORDER BY created_at DESC LIMIT 1",
    )?;
    Ok(stmt.query_row(params![book_id], |row| row.get(0)).optional()?)
}

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProseRunRecord> {
    Ok(ProseRunRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        chapter_id: row.get(2)?,
        tier: row.get(3)?,
        state: row.get(4)?,
        beat_index: row.get(5)?,
        card_snapshot: row.get(6)?,
        sample_text: row.get(7)?,
        last_inserted_text: row.get(8)?,
        log: row.get(9)?,
        // 旧库无该列时按空数组兜底（serde 读取同样 unwrap_or_default）。
        agent_messages: row
            .get::<_, Option<String>>(10)?
            .unwrap_or_else(|| "[]".to_string()),
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}
