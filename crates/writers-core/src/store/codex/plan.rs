//! codex_volume_plan / codex_chapter_plan：作战图（卷规划与章规划）。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

#[derive(Debug, Clone)]
pub struct VolumePlanRecord {
    pub id: String,
    pub book_id: String,
    pub title: String,
    pub from_chapter_id: Option<String>,
    pub to_chapter_id: Option<String>,
    pub goal: String,
    pub planned_ending: String,
    pub tone: String,
    pub created_at: String,
    pub updated_at: String,
}

const VOLUME_COLS: &str = "id, book_id, title, from_chapter_id, to_chapter_id, goal, planned_ending, tone, created_at, updated_at";

fn map_volume(row: &rusqlite::Row<'_>) -> rusqlite::Result<VolumePlanRecord> {
    Ok(VolumePlanRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        title: row.get(2)?,
        from_chapter_id: row.get(3)?,
        to_chapter_id: row.get(4)?,
        goal: row.get(5)?,
        planned_ending: row.get(6)?,
        tone: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub fn list_volume_plans(conn: &Connection, book_id: &str) -> AppResult<Vec<VolumePlanRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {VOLUME_COLS} FROM codex_volume_plan WHERE book_id = ?1 ORDER BY created_at ASC, id ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_volume)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_volume_plan(conn: &Connection, id: &str) -> AppResult<Option<VolumePlanRecord>> {
    let mut stmt =
        conn.prepare(&format!("SELECT {VOLUME_COLS} FROM codex_volume_plan WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_volume).optional()?)
}

pub fn insert_volume_plan(conn: &Connection, record: &VolumePlanRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_volume_plan ({VOLUME_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
        ),
        params![
            record.id,
            record.book_id,
            record.title,
            record.from_chapter_id,
            record.to_chapter_id,
            record.goal,
            record.planned_ending,
            record.tone,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_volume_plan(conn: &Connection, record: &VolumePlanRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_volume_plan SET title = ?2, from_chapter_id = ?3, to_chapter_id = ?4,
            goal = ?5, planned_ending = ?6, tone = ?7, updated_at = ?8 WHERE id = ?1",
        params![
            record.id,
            record.title,
            record.from_chapter_id,
            record.to_chapter_id,
            record.goal,
            record.planned_ending,
            record.tone,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_volume_plan(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute(
        "DELETE FROM codex_volume_plan WHERE id = ?1",
        params![id],
    )?)
}

// ---------- 章规划 ----------

#[derive(Debug, Clone)]
pub struct ChapterPlanRecord {
    pub chapter_id: String,
    pub book_id: String,
    pub intent: String,
    pub goal: String,
    /// JSON 数组，实体 id。
    pub cast: String,
    pub location_id: Option<String>,
    /// JSON 数组，剧情线 id。
    pub threads: String,
    pub ending_mood: String,
    /// JSON 数组。
    pub conflicts: String,
    pub updated_at: String,
}

const CHAPTER_PLAN_COLS: &str = "chapter_id, book_id, intent, goal, \"cast\", location_id, threads, ending_mood, conflicts, updated_at";

fn map_chapter_plan(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChapterPlanRecord> {
    Ok(ChapterPlanRecord {
        chapter_id: row.get(0)?,
        book_id: row.get(1)?,
        intent: row.get(2)?,
        goal: row.get(3)?,
        cast: row.get(4)?,
        location_id: row.get(5)?,
        threads: row.get(6)?,
        ending_mood: row.get(7)?,
        conflicts: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

/// 全书章规划，按章节顺序排列。
pub fn list_chapter_plans(conn: &Connection, book_id: &str) -> AppResult<Vec<ChapterPlanRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {0} FROM codex_chapter_plan p
          JOIN chapter c ON c.id = p.chapter_id
         WHERE p.book_id = ?1 ORDER BY c.order_index ASC",
        CHAPTER_PLAN_COLS
            .split(", ")
            .map(|col| format!("p.{col}"))
            .collect::<Vec<_>>()
            .join(", ")
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_chapter_plan)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_chapter_plan(conn: &Connection, chapter_id: &str) -> AppResult<Option<ChapterPlanRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {CHAPTER_PLAN_COLS} FROM codex_chapter_plan WHERE chapter_id = ?1"
    ))?;
    Ok(stmt.query_row(params![chapter_id], map_chapter_plan).optional()?)
}

pub fn insert_chapter_plan(conn: &Connection, record: &ChapterPlanRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_chapter_plan ({CHAPTER_PLAN_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
        ),
        params![
            record.chapter_id,
            record.book_id,
            record.intent,
            record.goal,
            record.cast,
            record.location_id,
            record.threads,
            record.ending_mood,
            record.conflicts,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_chapter_plan(conn: &Connection, record: &ChapterPlanRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_chapter_plan SET intent = ?2, goal = ?3, \"cast\" = ?4, location_id = ?5,
            threads = ?6, ending_mood = ?7, conflicts = ?8, updated_at = ?9 WHERE chapter_id = ?1",
        params![
            record.chapter_id,
            record.intent,
            record.goal,
            record.cast,
            record.location_id,
            record.threads,
            record.ending_mood,
            record.conflicts,
            record.updated_at
        ],
    )?;
    Ok(())
}

/// 每章最多一条，按主键 upsert。
pub fn upsert_chapter_plan(conn: &Connection, record: &ChapterPlanRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_chapter_plan ({CHAPTER_PLAN_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(chapter_id) DO UPDATE SET
               intent = excluded.intent,
               goal = excluded.goal,
               \"cast\" = excluded.\"cast\",
               location_id = excluded.location_id,
               threads = excluded.threads,
               ending_mood = excluded.ending_mood,
               conflicts = excluded.conflicts,
               updated_at = excluded.updated_at"
        ),
        params![
            record.chapter_id,
            record.book_id,
            record.intent,
            record.goal,
            record.cast,
            record.location_id,
            record.threads,
            record.ending_mood,
            record.conflicts,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_chapter_plan(conn: &Connection, chapter_id: &str) -> AppResult<usize> {
    Ok(conn.execute(
        "DELETE FROM codex_chapter_plan WHERE chapter_id = ?1",
        params![chapter_id],
    )?)
}

/// 删除实体时摘除章规划 cast 里的 JSON 引用（location_id 由外键 SET NULL）。
pub fn remove_entity_refs(conn: &Connection, book_id: &str, entity_id: &str) -> AppResult<()> {
    for record in list_chapter_plans(conn, book_id)? {
        let cast: Vec<String> = serde_json::from_str(&record.cast).unwrap_or_default();
        if !cast.iter().any(|member| member == entity_id) {
            continue;
        }
        let filtered: Vec<&String> = cast.iter().filter(|member| *member != entity_id).collect();
        conn.execute(
            "UPDATE codex_chapter_plan SET \"cast\" = ?2, updated_at = ?3 WHERE chapter_id = ?1",
            params![
                record.chapter_id,
                serde_json::to_string(&filtered).unwrap_or_else(|_| "[]".to_string()),
                record.updated_at
            ],
        )?;
    }
    Ok(())
}
