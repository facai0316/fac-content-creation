//! 事实账命令：列表、保存、删除。写入走 store 层校验（facet 枚举 + 文本长度 + 钉住上限）。

use crate::commands::AppContext;
use crate::shared::dto::{CodexFactDto, CodexFactInput};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::codex;

pub(crate) fn to_fact_dto(record: codex::FactRecord) -> CodexFactDto {
    CodexFactDto {
        id: record.id,
        book_id: record.book_id,
        entity_id: record.entity_id,
        text: record.text,
        facet: record.facet,
        slot: record.slot,
        limits: record.limits,
        from_chapter_id: record.from_chapter_id,
        to_chapter_id: record.to_chapter_id,
        source_chapter_id: record.source_chapter_id,
        evidence: record.evidence,
        origin: record.origin,
        locked: record.locked,
        is_pinned: record.is_pinned,
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}

impl AppContext {
    pub fn codex_facts(&self, book_id: &str) -> AppResult<Vec<CodexFactDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::list_facts(conn, book_id))?
            .into_iter()
            .map(to_fact_dto)
            .collect())
    }

    pub fn save_codex_fact(
        &self,
        book_id: &str,
        input: CodexFactInput,
    ) -> AppResult<CodexFactDto> {
        if input.text.trim().is_empty() {
            return Err(AppError::Validation("事实内容不能为空".to_string()));
        }
        if let Some(entity_id) = input.entity_id.as_deref() {
            let entity = self
                .store
                .with_conn(|conn| codex::find_entity(conn, entity_id))?
                .ok_or_else(|| AppError::NotFound(format!("实体 {entity_id}")))?;
            if entity.book_id != book_id {
                return Err(AppError::Validation("实体不属于这本书".to_string()));
            }
        }

        let now = now_iso();
        let record = match &input.id {
            Some(id) => {
                let mut record = self
                    .store
                    .with_conn(|conn| codex::find_fact(conn, id))?
                    .ok_or_else(|| AppError::NotFound(format!("事实 {id}")))?;
                record.entity_id = input.entity_id;
                record.text = input.text.trim().to_string();
                record.facet = input.facet;
                record.slot = input.slot;
                record.limits = input.limits;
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
                record.is_pinned = input.is_pinned;
                record.updated_at = now;
                self.store.with_conn(|conn| codex::update_fact(conn, &record))?;
                record
            }
            None => {
                let record = codex::FactRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    entity_id: input.entity_id,
                    text: input.text.trim().to_string(),
                    facet: input.facet,
                    slot: input.slot,
                    limits: input.limits,
                    from_chapter_id: input.from_chapter_id,
                    to_chapter_id: input.to_chapter_id,
                    source_chapter_id: None,
                    evidence: input.evidence.unwrap_or_default(),
                    origin: "manual".to_string(),
                    locked: input.locked,
                    is_pinned: input.is_pinned,
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.store.with_conn(|conn| codex::insert_fact(conn, &record))?;
                record
            }
        };
        Ok(to_fact_dto(record))
    }

    pub fn delete_codex_fact(&self, id: &str) -> AppResult<()> {
        let affected = self.store.with_conn(|conn| codex::delete_fact(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("事实 {id}")));
        }
        Ok(())
    }
}
