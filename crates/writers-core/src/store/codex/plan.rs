//! codex_volume_plan / codex_chapter_plan：作战图（卷规划与章规划）。

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::shared::error::{AppError, AppResult};

/// 作战卡节拍（ADR 0007）：流水线按拍生成正文的最小单元。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Beat {
    /// 出场实体 id。
    pub cast: Vec<String>,
    pub goal: String,
    pub obstacle: String,
    pub entry_state: String,
    pub exit_state: String,
}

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
    /// JSON 数组，节拍（Beat）。
    pub beats: String,
    /// JSON 数组，本章禁令。
    pub constraints: String,
    pub updated_at: String,
}

const CHAPTER_PLAN_COLS: &str = "chapter_id, book_id, intent, goal, \"cast\", location_id, threads, ending_mood, conflicts, beats, \"constraints\", updated_at";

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
        beats: row.get(9)?,
        constraints: row.get(10)?,
        updated_at: row.get(11)?,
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
            "INSERT INTO codex_chapter_plan ({CHAPTER_PLAN_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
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
            record.beats,
            record.constraints,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_chapter_plan(conn: &Connection, record: &ChapterPlanRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_chapter_plan SET intent = ?2, goal = ?3, \"cast\" = ?4, location_id = ?5,
            threads = ?6, ending_mood = ?7, conflicts = ?8, beats = ?9, \"constraints\" = ?10,
            updated_at = ?11 WHERE chapter_id = ?1",
        params![
            record.chapter_id,
            record.intent,
            record.goal,
            record.cast,
            record.location_id,
            record.threads,
            record.ending_mood,
            record.conflicts,
            record.beats,
            record.constraints,
            record.updated_at
        ],
    )?;
    Ok(())
}

/// 每章最多一条，按主键 upsert。
pub fn upsert_chapter_plan(conn: &Connection, record: &ChapterPlanRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_chapter_plan ({CHAPTER_PLAN_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(chapter_id) DO UPDATE SET
               intent = excluded.intent,
               goal = excluded.goal,
               \"cast\" = excluded.\"cast\",
               location_id = excluded.location_id,
               threads = excluded.threads,
               ending_mood = excluded.ending_mood,
               conflicts = excluded.conflicts,
               beats = excluded.beats,
               \"constraints\" = excluded.\"constraints\",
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
            record.beats,
            record.constraints,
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

// ---------- 节拍与禁令 ----------

/// 解析节拍 JSON 文本；解析失败返回空数组。
pub fn parse_beats(raw: &str) -> Vec<Beat> {
    serde_json::from_str(raw).unwrap_or_default()
}

/// 解析禁令 JSON 文本；解析失败返回空数组。
pub fn parse_constraints(raw: &str) -> Vec<String> {
    serde_json::from_str(raw).unwrap_or_default()
}

/// 禁令归一：去首尾空白后必须非空且不超过 50 字，不合格报校验错误。
pub fn validate_constraints(constraints: &[String]) -> AppResult<Vec<String>> {
    let mut normalized = Vec::new();
    for constraint in constraints {
        let trimmed = constraint.trim();
        if trimmed.is_empty() {
            return Err(AppError::Validation("禁令不能为空白".to_string()));
        }
        if trimmed.chars().count() > 50 {
            return Err(AppError::Validation(format!(
                "禁令「{}」超过 50 字",
                trimmed
            )));
        }
        normalized.push(trimmed.to_string());
    }
    Ok(normalized)
}

/// 节拍校验：cast 里的实体 id 必须是本书 status = "active" 的实体，
/// 对不上的从该拍 cast 里剔除并生成冲突说明；剔除后 cast 为空的拍保留。
/// 返回（合法的节拍，冲突说明）。
pub fn validate_beats(
    conn: &Connection,
    book_id: &str,
    beats: &[Beat],
) -> AppResult<(Vec<Beat>, Vec<String>)> {
    let entities = super::entity::list_entities(conn, book_id)?;
    let mut conflicts = Vec::new();
    let mut validated = Vec::with_capacity(beats.len());
    for (index, beat) in beats.iter().enumerate() {
        let number = index + 1;
        let mut cast = Vec::new();
        for id in &beat.cast {
            let entity = entities.iter().find(|entity| &entity.id == id);
            match entity {
                Some(entity) if entity.status == "active" => cast.push(id.clone()),
                Some(entity) => conflicts.push(format!(
                    "第 {number} 拍的出场人物「{}」不是本书的有效实体，已剔除",
                    entity.name
                )),
                None => conflicts.push(format!(
                    "第 {number} 拍的出场人物「{id}」不是本书的有效实体，已剔除"
                )),
            }
        }
        validated.push(Beat {
            cast,
            goal: beat.goal.clone(),
            obstacle: beat.obstacle.clone(),
            entry_state: beat.entry_state.clone(),
            exit_state: beat.exit_state.clone(),
        });
    }
    Ok((validated, conflicts))
}
