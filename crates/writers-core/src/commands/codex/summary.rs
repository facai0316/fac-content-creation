//! 章摘要命令：按章读取、按章保存（upsert）。删除随章节删除。

use crate::commands::AppContext;
use crate::shared::dto::{CodexChapterSummaryDto, CodexChapterSummaryInput};
use crate::shared::error::AppResult;
use crate::shared::now_iso;
use crate::store::codex;

fn to_summary_dto(record: codex::ChapterSummaryRecord) -> CodexChapterSummaryDto {
    CodexChapterSummaryDto {
        chapter_id: record.chapter_id,
        book_id: record.book_id,
        summary: record.summary,
        ending_mood: record.ending_mood,
        threads_touched: serde_json::from_str(&record.threads_touched).unwrap_or_default(),
        updated_at: record.updated_at,
    }
}

impl AppContext {
    /// 单章摘要；没有时返回空。
    pub fn codex_chapter_summary(
        &self,
        chapter_id: &str,
    ) -> AppResult<Option<CodexChapterSummaryDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::find_chapter_summary(conn, chapter_id))?
            .map(to_summary_dto))
    }

    /// 全书章摘要，按章节顺序排列（前情页用）。
    pub fn codex_chapter_summaries(
        &self,
        book_id: &str,
    ) -> AppResult<Vec<CodexChapterSummaryDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::list_chapter_summaries(conn, book_id))?
            .into_iter()
            .map(to_summary_dto)
            .collect())
    }

    pub fn save_codex_chapter_summary(
        &self,
        book_id: &str,
        input: CodexChapterSummaryInput,
    ) -> AppResult<CodexChapterSummaryDto> {
        // 章节必须属于本书。
        self.store
            .with_conn(|conn| super::chapter_order_in_book(conn, book_id, &input.chapter_id))?;
        let record = codex::ChapterSummaryRecord {
            chapter_id: input.chapter_id,
            book_id: book_id.to_string(),
            summary: input.summary,
            ending_mood: input.ending_mood.unwrap_or_default(),
            threads_touched: serde_json::to_string(&input.threads_touched.unwrap_or_default())
                .unwrap_or_else(|_| "[]".to_string()),
            updated_at: now_iso(),
        };
        self.store
            .with_conn(|conn| codex::upsert_chapter_summary(conn, &record))?;
        Ok(to_summary_dto(record))
    }
}
