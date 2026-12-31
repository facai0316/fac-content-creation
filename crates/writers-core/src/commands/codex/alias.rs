//! 别名账命令：列表、保存（同书唯一）、删除。

use crate::commands::AppContext;
use crate::shared::dto::{CodexAliasDto, CodexAliasInput};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::codex;

fn to_alias_dto(record: codex::AliasRecord) -> CodexAliasDto {
    CodexAliasDto {
        id: record.id,
        book_id: record.book_id,
        entity_id: record.entity_id,
        alias: record.alias,
        created_at: record.created_at,
    }
}

impl AppContext {
    pub fn codex_aliases(&self, book_id: &str) -> AppResult<Vec<CodexAliasDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::list_aliases(conn, book_id))?
            .into_iter()
            .map(to_alias_dto)
            .collect())
    }

    pub fn save_codex_alias(
        &self,
        book_id: &str,
        input: CodexAliasInput,
    ) -> AppResult<CodexAliasDto> {
        let alias = input.alias.trim().to_string();
        if alias.is_empty() {
            return Err(AppError::Validation("别名不能为空".to_string()));
        }
        // 实体必须属于本书。
        let entity = self
            .store
            .with_conn(|conn| codex::find_entity(conn, &input.entity_id))?
            .ok_or_else(|| AppError::NotFound(format!("实体 {}", input.entity_id)))?;
        if entity.book_id != book_id {
            return Err(AppError::Validation("实体不属于这本书".to_string()));
        }
        // 同一本书内别名唯一；更新时排除自身。
        self.store.with_conn(|conn| {
            let conflict: Option<String> = conn
                .query_row(
                    "SELECT id FROM codex_alias WHERE book_id = ?1 AND alias = ?2 AND id != ?3",
                    rusqlite::params![book_id, alias, input.id.as_deref().unwrap_or("")],
                    |row| row.get(0),
                )
                .ok();
            if conflict.is_some() {
                return Err(AppError::Validation(format!("别名「{alias}」已存在于这本书")));
            }
            Ok(())
        })?;

        let now = now_iso();
        let record = codex::AliasRecord {
            id: input.id.clone().unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            book_id: book_id.to_string(),
            entity_id: input.entity_id,
            alias,
            created_at: now.clone(),
            updated_at: now,
        };
        // store 层没有别名更新：更新 = 删旧行再写同 id 新行。
        if input.id.is_some() {
            self.store.with_conn(|conn| codex::delete_alias(conn, &record.id))?;
        }
        self.store.with_conn(|conn| codex::insert_alias(conn, &record))?;
        Ok(to_alias_dto(record))
    }

    pub fn delete_codex_alias(&self, id: &str) -> AppResult<()> {
        let affected = self.store.with_conn(|conn| codex::delete_alias(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("别名 {id}")));
        }
        Ok(())
    }
}
