//! 文风命令：文风档案（每书一份）、样章（每书最多 1 段启用）与未迁移的文风条目。

use crate::commands::AppContext;
use crate::shared::dto::{
    CodexCharacterVoice, CodexStyleProfileDto, CodexStyleProfileInput, CodexStyleSampleDto,
    CodexStyleSampleInput,
};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::codex;

fn to_profile_dto(record: codex::StyleProfileRecord) -> CodexStyleProfileDto {
    CodexStyleProfileDto {
        book_id: record.book_id,
        banned_words: serde_json::from_str(&record.banned_words).unwrap_or_default(),
        must_keep: serde_json::from_str(&record.must_keep).unwrap_or_default(),
        character_voice: serde_json::from_str(&record.character_voice).unwrap_or_default(),
        updated_at: record.updated_at,
    }
}

fn to_sample_dto(record: codex::StyleSampleRecord) -> CodexStyleSampleDto {
    CodexStyleSampleDto {
        id: record.id,
        book_id: record.book_id,
        text: record.text,
        source_chapter_id: record.source_chapter_id,
        active: record.active,
        created_at: record.created_at,
    }
}

impl AppContext {
    /// 每书一份的文风档案；没有时返回空。
    pub fn codex_style_profile(&self, book_id: &str) -> AppResult<Option<CodexStyleProfileDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::find_style_profile(conn, book_id))?
            .map(to_profile_dto))
    }

    pub fn save_codex_style_profile(
        &self,
        book_id: &str,
        input: CodexStyleProfileInput,
    ) -> AppResult<CodexStyleProfileDto> {
        // 未给出的数组沿用现值，避免前端局部保存时清掉其他字段。
        let existing = self
            .store
            .with_conn(|conn| codex::find_style_profile(conn, book_id))?;
        let banned_words = input
            .banned_words
            .unwrap_or_else(|| serde_json::from_str(&existing.as_ref().map(|r| r.banned_words.clone()).unwrap_or_default()).unwrap_or_default());
        let must_keep = input
            .must_keep
            .unwrap_or_else(|| serde_json::from_str(&existing.as_ref().map(|r| r.must_keep.clone()).unwrap_or_default()).unwrap_or_default());
        let character_voice: Vec<CodexCharacterVoice> = input
            .character_voice
            .unwrap_or_else(|| serde_json::from_str(&existing.as_ref().map(|r| r.character_voice.clone()).unwrap_or_default()).unwrap_or_default());
        let record = codex::StyleProfileRecord {
            book_id: book_id.to_string(),
            banned_words: serde_json::to_string(&banned_words)
                .unwrap_or_else(|_| "[]".to_string()),
            must_keep: serde_json::to_string(&must_keep).unwrap_or_else(|_| "[]".to_string()),
            character_voice: serde_json::to_string(&character_voice)
                .unwrap_or_else(|_| "[]".to_string()),
            updated_at: now_iso(),
        };
        self.store
            .with_conn(|conn| codex::upsert_style_profile(conn, &record))?;
        Ok(to_profile_dto(record))
    }

    pub fn codex_style_samples(&self, book_id: &str) -> AppResult<Vec<CodexStyleSampleDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::list_style_samples(conn, book_id))?
            .into_iter()
            .map(to_sample_dto)
            .collect())
    }

    pub fn save_codex_style_sample(
        &self,
        book_id: &str,
        input: CodexStyleSampleInput,
    ) -> AppResult<CodexStyleSampleDto> {
        if input.text.trim().is_empty() {
            return Err(AppError::Validation("样章文本不能为空".to_string()));
        }
        // 每本书最多 1 段启用：启用第 2 段是作者的误操作，命令层直接拒绝
        // （store 层的自动停用只是防御性兜底）。
        if input.active {
            let has_other = self.store.with_conn(|conn| {
                Ok(codex::list_style_samples(conn, book_id)?.into_iter().any(
                    |sample| sample.active && sample.id != input.id.as_deref().unwrap_or(""),
                ))
            })?;
            if has_other {
                return Err(AppError::Validation(
                    "每本书只能启用一段样章，请先停用当前启用段".to_string(),
                ));
            }
        }

        let now = now_iso();
        let record = match &input.id {
            Some(id) => {
                let mut record = self
                    .store
                    .with_conn(|conn| codex::find_style_sample(conn, id))?
                    .ok_or_else(|| AppError::NotFound(format!("样章 {id}")))?;
                record.text = input.text;
                if input.source_chapter_id.is_some() {
                    record.source_chapter_id = input.source_chapter_id;
                }
                record.active = input.active;
                self.store
                    .with_conn(|conn| codex::update_style_sample(conn, &record))?;
                record
            }
            None => {
                let record = codex::StyleSampleRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    text: input.text,
                    source_chapter_id: input.source_chapter_id,
                    active: input.active,
                    created_at: now,
                };
                self.store
                    .with_conn(|conn| codex::insert_style_sample(conn, &record))?;
                record
            }
        };
        Ok(to_sample_dto(record))
    }

    pub fn delete_codex_style_sample(&self, id: &str) -> AppResult<()> {
        let affected = self
            .store
            .with_conn(|conn| codex::delete_style_sample(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("样章 {id}")));
        }
        Ok(())
    }

    /// 0007 迁移留下的文风类条目（kind = style，仍存在 codex_entry 原表），
    /// 只读列出交给作者处理。
    pub fn codex_legacy_style_entries(&self, book_id: &str) -> AppResult<Vec<crate::shared::dto::CodexEntryDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::list_entries(conn, book_id))?
            .into_iter()
            .filter(|record| record.kind == "style")
            .map(to_entry_dto)
            .collect())
    }
}

fn to_entry_dto(record: codex::EntryRecord) -> crate::shared::dto::CodexEntryDto {
    crate::shared::dto::CodexEntryDto {
        id: record.id,
        book_id: record.book_id,
        entity_id: record.entity_id,
        kind: record.kind,
        title: record.title,
        content: record.content,
        is_pinned: record.is_pinned,
        from_chapter: record.from_chapter,
        to_chapter: record.to_chapter,
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}
