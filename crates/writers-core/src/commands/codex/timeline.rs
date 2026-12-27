//! 时间线账命令：按书列表、按章保存（upsert）。删除随章节删除，不提供独立删除命令。

use crate::commands::AppContext;
use crate::shared::dto::{CodexTimelineDto, CodexTimelineInput};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::codex;

fn to_timeline_dto(record: codex::TimelineRecord) -> CodexTimelineDto {
    CodexTimelineDto {
        chapter_id: record.chapter_id,
        book_id: record.book_id,
        chapter_no: record.chapter_no,
        story_time: record.story_time,
        events: record.events,
        outcome: record.outcome,
        updated_at: record.updated_at,
    }
}

impl AppContext {
    pub fn codex_timeline(&self, book_id: &str) -> AppResult<Vec<CodexTimelineDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::list_timelines(conn, book_id))?
            .into_iter()
            .map(to_timeline_dto)
            .collect())
    }

    pub fn save_codex_timeline(
        &self,
        book_id: &str,
        input: CodexTimelineInput,
    ) -> AppResult<CodexTimelineDto> {
        let now = now_iso();
        // 已有章节的行按章节定位，并校验章节属于本书；预埋行（章节尚不存在）按章号定位。
        let (chapter_id, chapter_no) = self.store.with_conn(|conn| {
            match input.chapter_id.as_deref() {
                Some(chapter_id) if !chapter_id.is_empty() => {
                    let chapter_no = super::chapter_order_in_book(conn, book_id, chapter_id)?;
                    Ok((Some(chapter_id.to_string()), chapter_no))
                }
                _ => {
                    let chapter_no = input
                        .chapter_no
                        .filter(|no| *no >= 1)
                        .ok_or_else(|| AppError::Validation("预埋时间线需要至少为 1 的章号".to_string()))?;
                    Ok((None, chapter_no))
                }
            }
        })?;
        let record = codex::TimelineRecord {
            id: uuid::Uuid::new_v4().to_string(),
            chapter_id,
            book_id: book_id.to_string(),
            chapter_no,
            story_time: input.story_time.unwrap_or_default(),
            events: input.events.unwrap_or_else(|| "[]".to_string()),
            outcome: input.outcome.unwrap_or_default(),
            updated_at: now,
        };
        self.store.with_conn(|conn| codex::upsert_timeline(conn, &record))?;
        let saved = self.store.with_conn(|conn| codex::find_timeline_at(conn, book_id, chapter_no))?;
        Ok(saved.map_or_else(|| to_timeline_dto(record), to_timeline_dto))
    }
}
