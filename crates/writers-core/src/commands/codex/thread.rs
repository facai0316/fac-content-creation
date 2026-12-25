//! 剧情线账命令：列表、保存、删除。

use crate::commands::AppContext;
use crate::shared::dto::{CodexThreadBeat, CodexThreadDto, CodexThreadInput};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::codex;

fn parse_beats(raw: &str) -> Vec<CodexThreadBeat> {
    serde_json::from_str(raw).unwrap_or_default()
}

pub(crate) fn to_thread_dto(record: codex::ThreadRecord) -> CodexThreadDto {
    CodexThreadDto {
        id: record.id,
        book_id: record.book_id,
        kind: record.kind,
        title: record.title,
        summary: record.summary,
        parties: serde_json::from_str(&record.parties).unwrap_or_default(),
        planted_chapter_id: record.planted_chapter_id,
        due_chapter_id: record.due_chapter_id,
        status: record.status,
        last_beat_chapter_id: record.last_beat_chapter_id,
        delivered_chapter_id: record.delivered_chapter_id,
        beats: parse_beats(&record.beats),
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}

impl AppContext {
    pub fn codex_threads(&self, book_id: &str) -> AppResult<Vec<CodexThreadDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::list_threads(conn, book_id))?
            .into_iter()
            .map(to_thread_dto)
            .collect())
    }

    pub fn save_codex_thread(
        &self,
        book_id: &str,
        input: CodexThreadInput,
    ) -> AppResult<CodexThreadDto> {
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err(AppError::Validation("剧情线标题不能为空".to_string()));
        }
        // parties 是实体 id：逐一校验存在且属于本书。
        let parties = input.parties.unwrap_or_default();
        for party in &parties {
            let entity = self
                .store
                .with_conn(|conn| codex::find_entity(conn, party))?
                .ok_or_else(|| AppError::NotFound(format!("实体 {party}")))?;
            if entity.book_id != book_id {
                return Err(AppError::Validation("实体不属于这本书".to_string()));
            }
        }
        let beats_json = input
            .beats
            .map(|beats| serde_json::to_string(&beats).unwrap_or_else(|_| "[]".to_string()));

        let now = now_iso();
        let record = match &input.id {
            Some(id) => {
                let mut record = self
                    .store
                    .with_conn(|conn| codex::find_thread(conn, id))?
                    .ok_or_else(|| AppError::NotFound(format!("剧情线 {id}")))?;
                record.kind = input.kind;
                record.title = title;
                record.summary = input.summary.unwrap_or_default();
                record.parties =
                    serde_json::to_string(&parties).unwrap_or_else(|_| "[]".to_string());
                if input.planted_chapter_id.is_some() {
                    record.planted_chapter_id = input.planted_chapter_id;
                }
                if input.due_chapter_id.is_some() {
                    record.due_chapter_id = input.due_chapter_id;
                }
                record.status = input.status;
                if input.last_beat_chapter_id.is_some() {
                    record.last_beat_chapter_id = input.last_beat_chapter_id;
                }
                if input.delivered_chapter_id.is_some() {
                    record.delivered_chapter_id = input.delivered_chapter_id;
                }
                if let Some(beats) = beats_json {
                    record.beats = beats;
                }
                record.updated_at = now;
                self.store.with_conn(|conn| codex::update_thread(conn, &record))?;
                record
            }
            None => {
                let record = codex::ThreadRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    kind: input.kind,
                    title,
                    summary: input.summary.unwrap_or_default(),
                    parties: serde_json::to_string(&parties)
                        .unwrap_or_else(|_| "[]".to_string()),
                    planted_chapter_id: input.planted_chapter_id,
                    due_chapter_id: input.due_chapter_id,
                    status: input.status,
                    last_beat_chapter_id: input.last_beat_chapter_id,
                    delivered_chapter_id: input.delivered_chapter_id,
                    beats: beats_json.unwrap_or_else(|| "[]".to_string()),
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.store.with_conn(|conn| codex::insert_thread(conn, &record))?;
                record
            }
        };
        Ok(to_thread_dto(record))
    }

    pub fn delete_codex_thread(&self, id: &str) -> AppResult<()> {
        let affected = self.store.with_conn(|conn| codex::delete_thread(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("剧情线 {id}")));
        }
        Ok(())
    }
}
