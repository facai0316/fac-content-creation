//! codex_ledger：自动入账流水（收件箱）。每条记录带反向操作 JSON（reverse），
//! 撤销时逐条执行：插入的删除、关闭的恢复、覆盖的还原。
//! status：posted（已入账，收件箱可见）/ kept（整章保留，不再提示）/ undone（已撤销）。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct LedgerRecord {
    pub id: String,
    pub book_id: String,
    pub chapter_id: Option<String>,
    pub proposal_id: Option<String>,
    pub kind: String,
    pub summary: String,
    pub payload: String,
    pub reverse: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

const LEDGER_COLS: &str =
    "id, book_id, chapter_id, proposal_id, kind, summary, payload, reverse, status, created_at, updated_at";

fn map_ledger(row: &rusqlite::Row<'_>) -> rusqlite::Result<LedgerRecord> {
    Ok(LedgerRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        chapter_id: row.get(2)?,
        proposal_id: row.get(3)?,
        kind: row.get(4)?,
        summary: row.get(5)?,
        payload: row.get(6)?,
        reverse: row.get(7)?,
        status: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

/// 收件箱：某书全部未撤销的入账记录（posted + kept，前端按 status 区分）。
pub fn list_posted(conn: &Connection, book_id: &str) -> AppResult<Vec<LedgerRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {LEDGER_COLS} FROM codex_ledger
          WHERE book_id = ?1 AND status IN ('posted', 'kept')
          ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_ledger)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// 某章已入账（posted）的记录，整章撤销/保留用。
pub fn list_posted_by_chapter(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
) -> AppResult<Vec<LedgerRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {LEDGER_COLS} FROM codex_ledger
          WHERE book_id = ?1 AND chapter_id = ?2 AND status = 'posted'
          ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id, chapter_id], map_ledger)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_ledger(conn: &Connection, id: &str) -> AppResult<Option<LedgerRecord>> {
    let mut stmt =
        conn.prepare(&format!("SELECT {LEDGER_COLS} FROM codex_ledger WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_ledger).optional()?)
}

pub fn insert_ledger(conn: &Connection, record: &LedgerRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_ledger ({LEDGER_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
        ),
        params![
            record.id,
            record.book_id,
            record.chapter_id,
            record.proposal_id,
            record.kind,
            record.summary,
            record.payload,
            record.reverse,
            record.status,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn set_ledger_status(conn: &Connection, id: &str, status: &str, updated_at: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_ledger SET status = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, status, updated_at],
    )?;
    Ok(())
}
