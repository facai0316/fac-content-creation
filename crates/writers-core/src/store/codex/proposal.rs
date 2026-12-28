//! codex_proposal：AI 提议的待确认变更。dedup_key 用于提案去重（与 book_id、status 联合索引）。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct ProposalRecord {
    pub id: String,
    pub book_id: String,
    pub payload: String,
    pub evidence: String,
    pub duplicate_of: Option<String>,
    pub status: String,
    pub source: String,
    pub dedup_key: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

const PROPOSAL_COLS: &str = "id, book_id, payload, evidence, duplicate_of, status, source, dedup_key, created_at, updated_at";

fn map_proposal(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProposalRecord> {
    Ok(ProposalRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        payload: row.get(2)?,
        evidence: row.get(3)?,
        duplicate_of: row.get(4)?,
        status: row.get(5)?,
        source: row.get(6)?,
        dedup_key: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub fn list_proposals(conn: &Connection, book_id: &str, pending_only: bool) -> AppResult<Vec<ProposalRecord>> {
    let sql = if pending_only {
        format!(
            "SELECT {PROPOSAL_COLS} FROM codex_proposal WHERE book_id = ?1 AND status = 'pending'
              ORDER BY created_at ASC"
        )
    } else {
        format!("SELECT {PROPOSAL_COLS} FROM codex_proposal WHERE book_id = ?1 ORDER BY created_at DESC")
    };
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(params![book_id], map_proposal)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_proposal(conn: &Connection, id: &str) -> AppResult<Option<ProposalRecord>> {
    let mut stmt =
        conn.prepare(&format!("SELECT {PROPOSAL_COLS} FROM codex_proposal WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_proposal).optional()?)
}

/// 按 dedup_key 找未决提案（去重判断用）。
pub fn find_pending_by_dedup_key(
    conn: &Connection,
    book_id: &str,
    dedup_key: &str,
) -> AppResult<Option<ProposalRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {PROPOSAL_COLS} FROM codex_proposal
          WHERE book_id = ?1 AND dedup_key = ?2 AND status = 'pending'
          ORDER BY created_at ASC LIMIT 1"
    ))?;
    Ok(stmt
        .query_row(params![book_id, dedup_key], map_proposal)
        .optional()?)
}

pub fn insert_proposal(conn: &Connection, record: &ProposalRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_proposal ({PROPOSAL_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
        ),
        params![
            record.id,
            record.book_id,
            record.payload,
            record.evidence,
            record.duplicate_of,
            record.status,
            record.source,
            record.dedup_key,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

/// 原地更新提案的载荷、依据、去重键与疑似重复（Agent 纠正提案卡用），状态不变。
pub fn update_proposal(conn: &Connection, record: &ProposalRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_proposal
          SET payload = ?2, evidence = ?3, duplicate_of = ?4, dedup_key = ?5, updated_at = ?6
          WHERE id = ?1",
        params![
            record.id,
            record.payload,
            record.evidence,
            record.duplicate_of,
            record.dedup_key,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn set_proposal_status(conn: &Connection, id: &str, status: &str, updated_at: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_proposal SET status = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, status, updated_at],
    )?;
    Ok(())
}
