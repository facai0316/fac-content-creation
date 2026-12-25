//! 状态账命令：列表、保存、删除。同实体同 key 的同类替换在 store 层完成。

use crate::commands::AppContext;
use crate::shared::dto::{CodexStateDto, CodexStateInput};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::codex;

pub(crate) fn to_state_dto(record: codex::StateRecord) -> CodexStateDto {
    CodexStateDto {
        id: record.id,
        book_id: record.book_id,
        entity_id: record.entity_id,
        key: record.key,
        value: record.value,
        from_chapter_id: record.from_chapter_id,
        to_chapter_id: record.to_chapter_id,
        evidence: record.evidence,
        origin: record.origin,
        locked: record.locked,
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}

impl AppContext {
    pub fn codex_states(&self, book_id: &str) -> AppResult<Vec<CodexStateDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::list_states(conn, book_id))?
            .into_iter()
            .map(to_state_dto)
            .collect())
    }

    pub fn save_codex_state(
        &self,
        book_id: &str,
        input: CodexStateInput,
    ) -> AppResult<CodexStateDto> {
        let entity = self
            .store
            .with_conn(|conn| codex::find_entity(conn, &input.entity_id))?
            .ok_or_else(|| AppError::NotFound(format!("实体 {}", input.entity_id)))?;
        if entity.book_id != book_id {
            return Err(AppError::Validation("实体不属于这本书".to_string()));
        }

        let now = now_iso();
        let record = match &input.id {
            Some(id) => {
                let mut record = self
                    .store
                    .with_conn(|conn| codex::find_state(conn, id))?
                    .ok_or_else(|| AppError::NotFound(format!("状态 {id}")))?;
                record.entity_id = input.entity_id;
                record.key = input.key;
                record.value = input.value.unwrap_or_default();
                if input.from_chapter_id.is_some() {
                    record.from_chapter_id = input.from_chapter_id;
                }
                if input.to_chapter_id.is_some() {
                    record.to_chapter_id = input.to_chapter_id;
                }
                if let Some(evidence) = input.evidence {
                    record.evidence = evidence;
                }
                record.locked = input.locked;
                record.updated_at = now;
                self.store.with_conn(|conn| codex::update_state(conn, &record))?;
                record
            }
            None => {
                let record = codex::StateRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    entity_id: input.entity_id,
                    key: input.key,
                    value: input.value.unwrap_or_default(),
                    from_chapter_id: input.from_chapter_id,
                    to_chapter_id: input.to_chapter_id,
                    evidence: input.evidence.unwrap_or_default(),
                    origin: "manual".to_string(),
                    locked: input.locked,
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.store.with_conn(|conn| codex::insert_state(conn, &record))?;
                record
            }
        };
        Ok(to_state_dto(record))
    }

    pub fn delete_codex_state(&self, id: &str) -> AppResult<()> {
        let affected = self.store.with_conn(|conn| codex::delete_state(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("状态 {id}")));
        }
        Ok(())
    }
}
