//! 时间线账命令：按书列表、按章保存（upsert）。删除随章节删除，不提供独立删除命令。

use crate::commands::AppContext;
use crate::shared::dto::{CodexTimelineDto, CodexTimelineInput};
use crate::shared::error::AppResult;
use crate::shared::now_iso;
use crate::store::codex;

fn to_timeline_dto(record: codex::TimelineRecord) -> CodexTimelineDto {
    CodexTimelineDto {
        chapter_id: record.chapter_id,
        book_id: record.book_id,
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
        // 章节必须属于本书（防止把时间线写到别的书的章节上）。
        self.store
            .with_conn(|conn| super::chapter_order_in_book(conn, book_id, &input.chapter_id))?;
        let now = now_iso();
        let record = codex::TimelineRecord {
            chapter_id: input.chapter_id,
            book_id: book_id.to_string(),
            story_time: input.story_time.unwrap_or_default(),
            events: input.events.unwrap_or_else(|| "[]".to_string()),
            outcome: input.outcome.unwrap_or_default(),
            updated_at: now,
        };
        self.store.with_conn(|conn| codex::upsert_timeline(conn, &record))?;
        Ok(to_timeline_dto(record))
    }
}
