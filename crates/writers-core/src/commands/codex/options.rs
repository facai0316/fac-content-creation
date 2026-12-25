//! 书级设定集选项（book.codex_options）：读取与保存。
//! codex_options 是 JSON 对象，当前只有 knowledge_enabled 一个键。

use rusqlite::params;

use crate::commands::AppContext;
use crate::shared::dto::{CodexOptionsDto, CodexOptionsInput};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;

/// 读取 knowledge_enabled（默认关闭）；书不存在时报错。
pub(crate) fn codex_knowledge_enabled(
    conn: &rusqlite::Connection,
    book_id: &str,
) -> AppResult<bool> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT codex_options FROM book WHERE id = ?1",
            params![book_id],
            |row| row.get(0),
        )
        .map_err(|_| AppError::NotFound(format!("书籍 {book_id}")))?;
    let value: serde_json::Value =
        serde_json::from_str(&raw.unwrap_or_else(|| "{}".to_string())).unwrap_or_default();
    Ok(value
        .get("knowledgeEnabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false))
}

impl AppContext {
    pub fn codex_options(&self, book_id: &str) -> AppResult<CodexOptionsDto> {
        let enabled = self
            .store
            .with_conn(|conn| codex_knowledge_enabled(conn, book_id))?;
        Ok(CodexOptionsDto {
            knowledge_enabled: enabled,
        })
    }

    pub fn save_codex_options(
        &self,
        book_id: &str,
        input: CodexOptionsInput,
    ) -> AppResult<CodexOptionsDto> {
        self.store.with_conn(|conn| {
            // 读改写：保留 codex_options 里的其他键。
            let raw: String = conn
                .query_row(
                    "SELECT codex_options FROM book WHERE id = ?1",
                    params![book_id],
                    |row| row.get(0),
                )
                .map_err(|_| AppError::NotFound(format!("书籍 {book_id}")))?;
            let mut value: serde_json::Value =
                serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::json!({}));
            value["knowledgeEnabled"] = serde_json::Value::Bool(input.knowledge_enabled);
            let updated = serde_json::to_string(&value)
                .map_err(|error| AppError::Internal(format!("选项序列化失败：{error}")))?;
            conn.execute(
                "UPDATE book SET codex_options = ?2, updated_at = ?3 WHERE id = ?1",
                params![book_id, updated, now_iso()],
            )?;
            Ok(())
        })?;
        Ok(CodexOptionsDto {
            knowledge_enabled: input.knowledge_enabled,
        })
    }
}
