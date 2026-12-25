//! 实测验证（08 阶段）：维护耗时埋点写入与指标统计。
//! 主指标（每章维护分钟数）的数据来自前端埋点；次指标（自动入账率、撤销率、
//! 待确认积压）直接从账本与提案表算出。裁到关键项、检索噪音属人工抽样，不在此处。

use rusqlite::Connection;

use super::validate_enum;
use crate::commands::AppContext;
use crate::shared::dto::{CodexMaintenanceRowDto, CodexMetricsDto};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::codex::{self, maintenance, MAINTENANCE_SURFACES};

/// 记录一次维护耗时埋点。seconds ≤ 0 忽略，非法分项报错。
pub fn record_maintenance(
    conn: &Connection,
    book_id: &str,
    chapter_id: Option<&str>,
    surface: &str,
    seconds: i64,
) -> AppResult<()> {
    validate_enum(surface, MAINTENANCE_SURFACES, "维护分项")?;
    if seconds <= 0 {
        return Ok(());
    }
    // 章节归属可选：文风页等场景可能没有当前章。
    if let Some(chapter_id) = chapter_id {
        let chapter = crate::store::chapter::find(conn, chapter_id)?
            .ok_or_else(|| AppError::NotFound(format!("章节 {chapter_id}")))?;
        if chapter.book_id != book_id {
            return Err(AppError::Validation("章节不属于这本书".to_string()));
        }
    }
    codex::insert_maintenance(
        conn,
        &uuid::Uuid::new_v4().to_string(),
        book_id,
        chapter_id,
        surface,
        seconds,
        &now_iso(),
    )
}

/// 指标统计：埋点按章聚合 + 次指标。抽取总条数以「已入账 + 抽取产生的待确认」
/// 估计（丢弃的重复/屏蔽提案未落库，无法回溯，比率只会略偏高）。
pub fn codex_metrics(conn: &Connection, book_id: &str) -> AppResult<CodexMetricsDto> {
    let count = |status: &str| -> AppResult<i64> {
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM codex_ledger WHERE book_id = ?1 AND status = ?2",
            rusqlite::params![book_id, status],
            |row| row.get(0),
        )?)
    };
    let posted_total = count("posted")? + count("kept")?;
    let undone_total = count("undone")?;
    let (pending_extract, inbox_backlog): (i64, i64) = conn.query_row(
        "SELECT
             COALESCE(SUM(CASE WHEN source = 'extract' THEN 1 ELSE 0 END), 0),
             COUNT(*)
           FROM codex_proposal WHERE book_id = ?1 AND status = 'pending'",
        rusqlite::params![book_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;

    let extract_total = posted_total + pending_extract;
    let auto_post_rate = if extract_total > 0 {
        posted_total as f64 / extract_total as f64
    } else {
        0.0
    };
    let posted_ever = posted_total + undone_total;
    let undo_rate = if posted_ever > 0 {
        undone_total as f64 / posted_ever as f64
    } else {
        0.0
    };

    let maintenance = maintenance::maintenance_rows(conn, book_id)?
        .into_iter()
        .map(|row| CodexMaintenanceRowDto {
            chapter_id: row.chapter_id,
            chapter_no: row.chapter_no,
            proposal_secs: row.proposal_secs,
            plan_secs: row.plan_secs,
            timeline_secs: row.timeline_secs,
            style_secs: row.style_secs,
            total_secs: row.proposal_secs + row.plan_secs + row.timeline_secs + row.style_secs,
        })
        .collect();

    Ok(CodexMetricsDto {
        posted_total,
        undone_total,
        pending_extract,
        auto_post_rate,
        undo_rate,
        inbox_backlog,
        maintenance,
    })
}

impl AppContext {
    /// 写入一次维护耗时埋点。
    pub fn codex_log_maintenance(
        &self,
        book_id: &str,
        chapter_id: Option<&str>,
        surface: &str,
        seconds: i64,
    ) -> AppResult<()> {
        self.store
            .with_conn(|conn| record_maintenance(conn, book_id, chapter_id, surface, seconds))
    }

    /// 实测指标统计。
    pub fn codex_metrics(&self, book_id: &str) -> AppResult<CodexMetricsDto> {
        self.store.with_conn(|conn| codex_metrics(conn, book_id))
    }
}
