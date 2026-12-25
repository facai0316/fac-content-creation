//! 知情账命令：列表（knowledge_enabled 关闭时返回空）、保存、删除。
//! 知情只由作者手动标记，不进入 AI 抽取，因此没有提案变体。

use crate::commands::AppContext;
use crate::shared::dto::{CodexKnowledgeDto, CodexKnowledgeInput};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::codex;

fn to_knowledge_dto(record: codex::KnowledgeRecord) -> CodexKnowledgeDto {
    CodexKnowledgeDto {
        id: record.id,
        book_id: record.book_id,
        knower_id: record.knower_id,
        target_type: record.target_type,
        target_id: record.target_id,
        learned_chapter_id: record.learned_chapter_id,
        how: record.how,
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}

impl AppContext {
    pub fn codex_knowledge(&self, book_id: &str) -> AppResult<Vec<CodexKnowledgeDto>> {
        // 知情查询与注入共用同一个开关：关闭时列表为空，数据保留不删。
        let enabled = self.store.with_conn(|conn| {
            super::options::codex_knowledge_enabled(conn, book_id)
        })?;
        if !enabled {
            return Ok(Vec::new());
        }
        Ok(self
            .store
            .with_conn(|conn| codex::list_knowledge(conn, book_id))?
            .into_iter()
            .map(to_knowledge_dto)
            .collect())
    }

    pub fn save_codex_knowledge(
        &self,
        book_id: &str,
        input: CodexKnowledgeInput,
    ) -> AppResult<CodexKnowledgeDto> {
        let knower = self
            .store
            .with_conn(|conn| codex::find_entity(conn, &input.knower_id))?
            .ok_or_else(|| AppError::NotFound(format!("实体 {}", input.knower_id)))?;
        if knower.book_id != book_id {
            return Err(AppError::Validation("实体不属于这本书".to_string()));
        }
        if let Some(chapter_id) = input.learned_chapter_id.as_deref() {
            self.store
                .with_conn(|conn| super::chapter_order_in_book(conn, book_id, chapter_id))?;
        }

        let now = now_iso();
        let record = match &input.id {
            Some(id) => {
                let mut record = self
                    .store
                    .with_conn(|conn| codex::find_knowledge(conn, id))?
                    .ok_or_else(|| AppError::NotFound(format!("知情记录 {id}")))?;
                record.knower_id = input.knower_id;
                record.target_type = input.target_type;
                record.target_id = input.target_id;
                if input.learned_chapter_id.is_some() {
                    record.learned_chapter_id = input.learned_chapter_id;
                }
                record.how = input.how;
                record.updated_at = now;
                self.store
                    .with_conn(|conn| codex::update_knowledge(conn, &record))?;
                record
            }
            None => {
                let record = codex::KnowledgeRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    knower_id: input.knower_id,
                    target_type: input.target_type,
                    target_id: input.target_id,
                    learned_chapter_id: input.learned_chapter_id,
                    how: input.how,
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.store
                    .with_conn(|conn| codex::insert_knowledge(conn, &record))?;
                record
            }
        };
        Ok(to_knowledge_dto(record))
    }

    pub fn delete_codex_knowledge(&self, id: &str) -> AppResult<()> {
        let affected = self
            .store
            .with_conn(|conn| codex::delete_knowledge(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("知情记录 {id}")));
        }
        Ok(())
    }
}
