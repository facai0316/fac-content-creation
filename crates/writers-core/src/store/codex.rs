//! codex 五张表的读写：实体 / 条目 / 关系 / 历程 / 提案。
//!
//! aliases 与 payload 以 JSON TEXT 落库，解析在 DTO 层完成，store 只搬运字符串。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::AppResult;

// ---------- codex_entity ----------

#[derive(Debug, Clone)]
pub struct EntityRecord {
    pub id: String,
    pub book_id: String,
    pub category: String,
    pub name: String,
    pub aliases: String,
    pub summary: String,
    pub status: String,
    pub is_pinned: bool,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
}

const ENTITY_COLS: &str = "id, book_id, category, name, aliases, summary, status, is_pinned, source, created_at, updated_at";

fn map_entity(row: &rusqlite::Row<'_>) -> rusqlite::Result<EntityRecord> {
    Ok(EntityRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        category: row.get(2)?,
        name: row.get(3)?,
        aliases: row.get(4)?,
        summary: row.get(5)?,
        status: row.get(6)?,
        is_pinned: row.get::<_, i64>(7)? != 0,
        source: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

pub fn list_entities(conn: &Connection, book_id: &str) -> AppResult<Vec<EntityRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ENTITY_COLS} FROM codex_entity WHERE book_id = ?1 ORDER BY category ASC, name ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_entity)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn find_entity(conn: &Connection, id: &str) -> AppResult<Option<EntityRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {ENTITY_COLS} FROM codex_entity WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_entity).optional()?)
}

/// 按 name 或别名精确解析实体（大小写不敏感），提案物化与 Agent 工具共用。
pub fn find_entity_by_name(conn: &Connection, book_id: &str, name: &str) -> AppResult<Option<EntityRecord>> {
    let rows = list_entities(conn, book_id)?;
    let target = name.trim().to_lowercase();
    Ok(rows.into_iter().find(|record| {
        record.name.trim().to_lowercase() == target
            || serde_json::from_str::<Vec<String>>(&record.aliases)
                .unwrap_or_default()
                .iter()
                .any(|alias| alias.trim().to_lowercase() == target)
    }))
}

pub fn insert_entity(conn: &Connection, record: &EntityRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_entity ({ENTITY_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
        ),
        params![
            record.id,
            record.book_id,
            record.category,
            record.name,
            record.aliases,
            record.summary,
            record.status,
            record.is_pinned as i64,
            record.source,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_entity(conn: &Connection, record: &EntityRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_entity SET category = ?2, name = ?3, aliases = ?4, summary = ?5,
            status = ?6, is_pinned = ?7, updated_at = ?8 WHERE id = ?1",
        params![
            record.id,
            record.category,
            record.name,
            record.aliases,
            record.summary,
            record.status,
            record.is_pinned as i64,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_entity(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_entity WHERE id = ?1", params![id])?)
}

// ---------- codex_entry ----------

#[derive(Debug, Clone)]
pub struct EntryRecord {
    pub id: String,
    pub book_id: String,
    pub entity_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub content: String,
    pub is_pinned: bool,
    /// 起始生效章号（含）。
    pub from_chapter: i64,
    /// 最后生效章号（含）；NULL = 一直生效。
    pub to_chapter: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

const ENTRY_COLS: &str =
    "id, book_id, entity_id, kind, title, content, is_pinned, from_chapter, to_chapter, created_at, updated_at";

fn map_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<EntryRecord> {
    Ok(EntryRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        entity_id: row.get(2)?,
        kind: row.get(3)?,
        title: row.get(4)?,
        content: row.get(5)?,
        is_pinned: row.get::<_, i64>(6)? != 0,
        from_chapter: row.get(7)?,
        to_chapter: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

pub fn list_entries(conn: &Connection, book_id: &str) -> AppResult<Vec<EntryRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ENTRY_COLS} FROM codex_entry WHERE book_id = ?1 ORDER BY is_pinned DESC, created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_entry)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// 第 chapter 章时点有效的条目：from_chapter（含）起、to_chapter（含）止。
pub fn list_valid_entries(conn: &Connection, book_id: &str, chapter: i64) -> AppResult<Vec<EntryRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ENTRY_COLS} FROM codex_entry WHERE book_id = ?1
           AND from_chapter <= ?2 AND (to_chapter IS NULL OR to_chapter >= ?2)
          ORDER BY is_pinned DESC, created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id, chapter], map_entry)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// 实体 + 标题定位未过期条目（提案物化关旧行用）。
pub fn list_open_entries_by_title(
    conn: &Connection,
    book_id: &str,
    entity_id: &str,
    title: &str,
) -> AppResult<Vec<EntryRecord>> {
    let rows = list_entries(conn, book_id)?;
    Ok(rows
        .into_iter()
        .filter(|record| {
            record.entity_id.as_deref() == Some(entity_id)
                && record.title == title
                && record.to_chapter.is_none()
        })
        .collect())
}

pub fn find_entry(conn: &Connection, id: &str) -> AppResult<Option<EntryRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {ENTRY_COLS} FROM codex_entry WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_entry).optional()?)
}

pub fn insert_entry(conn: &Connection, record: &EntryRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_entry ({ENTRY_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
        ),
        params![
            record.id,
            record.book_id,
            record.entity_id,
            record.kind,
            record.title,
            record.content,
            record.is_pinned as i64,
            record.from_chapter,
            record.to_chapter,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_entry(conn: &Connection, record: &EntryRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_entry SET entity_id = ?2, kind = ?3, title = ?4, content = ?5,
            is_pinned = ?6, from_chapter = ?7, to_chapter = ?8, updated_at = ?9 WHERE id = ?1",
        params![
            record.id,
            record.entity_id,
            record.kind,
            record.title,
            record.content,
            record.is_pinned as i64,
            record.from_chapter,
            record.to_chapter,
            record.updated_at
        ],
    )?;
    Ok(())
}

/// 关闭条目（第 to_chapter 章含此前生效），仅对未关闭的行生效。
pub fn close_entry(conn: &Connection, id: &str, to_chapter: i64, updated_at: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_entry SET to_chapter = ?2, updated_at = ?3 WHERE id = ?1 AND to_chapter IS NULL",
        params![id, to_chapter, updated_at],
    )?;
    Ok(())
}

pub fn delete_entry(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_entry WHERE id = ?1", params![id])?)
}

// ---------- codex_relation ----------

#[derive(Debug, Clone)]
pub struct RelationRecord {
    pub id: String,
    pub book_id: String,
    pub from_id: String,
    pub to_id: String,
    pub relation: String,
    pub kind: String,
    pub note: String,
    pub from_chapter: i64,
    pub to_chapter: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

const RELATION_COLS: &str =
    "id, book_id, from_id, to_id, relation, kind, note, from_chapter, to_chapter, created_at, updated_at";

fn map_relation(row: &rusqlite::Row<'_>) -> rusqlite::Result<RelationRecord> {
    Ok(RelationRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        from_id: row.get(2)?,
        to_id: row.get(3)?,
        relation: row.get(4)?,
        kind: row.get(5)?,
        note: row.get(6)?,
        from_chapter: row.get(7)?,
        to_chapter: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

pub fn list_relations(conn: &Connection, book_id: &str) -> AppResult<Vec<RelationRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {RELATION_COLS} FROM codex_relation WHERE book_id = ?1
          ORDER BY from_chapter ASC, created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_relation)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// 第 N 章时点仍有效的关系：`from_chapter <= N` 且（未关闭或关闭章 >= N）。
pub fn list_valid_relations(conn: &Connection, book_id: &str, chapter: i64) -> AppResult<Vec<RelationRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {RELATION_COLS} FROM codex_relation WHERE book_id = ?1
           AND from_chapter <= ?2 AND (to_chapter IS NULL OR to_chapter >= ?2)
          ORDER BY created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id, chapter], map_relation)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// 两实体间的当前有效关系（任意方向），关系变更时关旧行用。
pub fn list_active_between(conn: &Connection, book_id: &str, a: &str, b: &str) -> AppResult<Vec<RelationRecord>> {
    let rows = list_relations(conn, book_id)?;
    Ok(rows
        .into_iter()
        .filter(|record| {
            record.to_chapter.is_none()
                && ((record.from_id == a && record.to_id == b)
                    || (record.from_id == b && record.to_id == a))
        })
        .collect())
}

pub fn find_relation(conn: &Connection, id: &str) -> AppResult<Option<RelationRecord>> {
    let mut stmt =
        conn.prepare(&format!("SELECT {RELATION_COLS} FROM codex_relation WHERE id = ?1"))?;
    Ok(stmt.query_row(params![id], map_relation).optional()?)
}

pub fn insert_relation(conn: &Connection, record: &RelationRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_relation ({RELATION_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
        ),
        params![
            record.id,
            record.book_id,
            record.from_id,
            record.to_id,
            record.relation,
            record.kind,
            record.note,
            record.from_chapter,
            record.to_chapter,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

/// 关闭一段关系的有效期（to_chapter 语义：该章起失效）。
pub fn close_relation(conn: &Connection, id: &str, to_chapter: i64, updated_at: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_relation SET to_chapter = ?2, updated_at = ?3 WHERE id = ?1 AND to_chapter IS NULL",
        params![id, to_chapter, updated_at],
    )?;
    Ok(())
}

pub fn update_relation(conn: &Connection, record: &RelationRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_relation SET from_id = ?2, to_id = ?3, relation = ?4, kind = ?5,
            note = ?6, from_chapter = ?7, to_chapter = ?8, updated_at = ?9 WHERE id = ?1",
        params![
            record.id,
            record.from_id,
            record.to_id,
            record.relation,
            record.kind,
            record.note,
            record.from_chapter,
            record.to_chapter,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_relation(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_relation WHERE id = ?1", params![id])?)
}

// ---------- codex_event ----------

#[derive(Debug, Clone)]
pub struct EventRecord {
    pub id: String,
    pub book_id: String,
    pub entity_id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub chapter_index: Option<i64>,
    pub story_time: String,
    pub importance: i64,
    pub created_at: String,
    pub updated_at: String,
}

const EVENT_COLS: &str =
    "id, book_id, entity_id, kind, title, detail, chapter_index, story_time, importance, created_at, updated_at";

fn map_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<EventRecord> {
    Ok(EventRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        entity_id: row.get(2)?,
        kind: row.get(3)?,
        title: row.get(4)?,
        detail: row.get(5)?,
        chapter_index: row.get(6)?,
        story_time: row.get(7)?,
        importance: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

/// 全书事件流：开篇前历史（NULL 章）在最前，其余按章节升序。
pub fn list_events(conn: &Connection, book_id: &str) -> AppResult<Vec<EventRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {EVENT_COLS} FROM codex_event WHERE book_id = ?1
          ORDER BY chapter_index IS NOT NULL ASC, COALESCE(chapter_index, 0) ASC, created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![book_id], map_event)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_events_by_entity(conn: &Connection, entity_id: &str) -> AppResult<Vec<EventRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {EVENT_COLS} FROM codex_event WHERE entity_id = ?1
          ORDER BY chapter_index IS NOT NULL ASC, COALESCE(chapter_index, 0) ASC, created_at ASC"
    ))?;
    let rows = stmt
        .query_map(params![entity_id], map_event)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn insert_event(conn: &Connection, record: &EventRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_event ({EVENT_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
        ),
        params![
            record.id,
            record.book_id,
            record.entity_id,
            record.kind,
            record.title,
            record.detail,
            record.chapter_index,
            record.story_time,
            record.importance,
            record.created_at,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn update_event(conn: &Connection, record: &EventRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE codex_event SET entity_id = ?2, kind = ?3, title = ?4, detail = ?5,
            chapter_index = ?6, story_time = ?7, importance = ?8, updated_at = ?9 WHERE id = ?1",
        params![
            record.id,
            record.entity_id,
            record.kind,
            record.title,
            record.detail,
            record.chapter_index,
            record.story_time,
            record.importance,
            record.updated_at
        ],
    )?;
    Ok(())
}

pub fn delete_event(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM codex_event WHERE id = ?1", params![id])?)
}

// ---------- codex_proposal ----------

#[derive(Debug, Clone)]
pub struct ProposalRecord {
    pub id: String,
    pub book_id: String,
    pub payload: String,
    pub evidence: String,
    pub duplicate_of: Option<String>,
    pub status: String,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
}

const PROPOSAL_COLS: &str =
    "id, book_id, payload, evidence, duplicate_of, status, source, created_at, updated_at";

fn map_proposal(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProposalRecord> {
    Ok(ProposalRecord {
        id: row.get(0)?,
        book_id: row.get(1)?,
        payload: row.get(2)?,
        evidence: row.get(3)?,
        duplicate_of: row.get(4)?,
        status: row.get(5)?,
        source: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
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

pub fn insert_proposal(conn: &Connection, record: &ProposalRecord) -> AppResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO codex_proposal ({PROPOSAL_COLS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
        ),
        params![
            record.id,
            record.book_id,
            record.payload,
            record.evidence,
            record.duplicate_of,
            record.status,
            record.source,
            record.created_at,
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
