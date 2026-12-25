//! codex_maintenance_log：作者维护耗时埋点（08 阶段）。前端按分项面板可见期间
//! 累计秒数写入；指标统计按章 × 分项聚合，供「每章维护分钟数」实测记录。

use rusqlite::{params, Connection};

use crate::shared::error::AppResult;

/// 埋点分项，口径与 08 计划的分项一致。
pub const MAINTENANCE_SURFACES: &[&str] = &["proposal", "plan", "timeline", "style"];

/// 逐条写入一次累计时长。seconds ≤ 0 直接忽略（无操作不产生记录）。
pub fn insert_maintenance(
    conn: &Connection,
    id: &str,
    book_id: &str,
    chapter_id: Option<&str>,
    surface: &str,
    seconds: i64,
    created_at: &str,
) -> AppResult<()> {
    if seconds <= 0 {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO codex_maintenance_log (id, book_id, chapter_id, surface, seconds, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, book_id, chapter_id, surface, seconds, created_at],
    )?;
    Ok(())
}

/// 一章的分项累计秒数。chapter_no = order_index + 1，无章节归属时为 0。
#[derive(Debug, Clone, Default)]
pub struct MaintenanceRow {
    pub chapter_id: String,
    pub chapter_no: i64,
    pub proposal_secs: i64,
    pub plan_secs: i64,
    pub timeline_secs: i64,
    pub style_secs: i64,
}

/// 按章 × 分项聚合某书的全部埋点。
pub fn maintenance_rows(conn: &Connection, book_id: &str) -> AppResult<Vec<MaintenanceRow>> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(l.chapter_id, ''), COALESCE(c.order_index + 1, 0), l.surface, SUM(l.seconds)
           FROM codex_maintenance_log l
           LEFT JOIN chapter c ON c.id = l.chapter_id
          WHERE l.book_id = ?1
          GROUP BY 1, 2, 3",
    )?;
    let rows = stmt
        .query_map(params![book_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, rusqlite::Error>>()?;

    // 顺序：无归属在前，其余按章号升序。
    let mut rows: Vec<(String, i64, String, i64)> = rows;
    rows.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

    let mut result: Vec<MaintenanceRow> = Vec::new();
    for (chapter_id, chapter_no, surface, seconds) in rows {
        let row = match result.last_mut() {
            Some(row) if row.chapter_id == chapter_id => row,
            _ => {
                result.push(MaintenanceRow {
                    chapter_id: chapter_id.clone(),
                    chapter_no,
                    ..Default::default()
                });
                result.last_mut().expect("刚 push 的行")
            }
        };
        match surface.as_str() {
            "proposal" => row.proposal_secs += seconds,
            "plan" => row.plan_secs += seconds,
            "timeline" => row.timeline_secs += seconds,
            "style" => row.style_secs += seconds,
            _ => {}
        }
    }
    Ok(result)
}
