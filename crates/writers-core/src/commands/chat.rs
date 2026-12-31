//! chat 用例：AI 对话记录入库（原 localStorage 承载，数据同步的前提）。
//! 整段落盘语义与前端一致：保存 = 现用会话 upsert + 消息逐条 upsert + 删多余消息；
//! 归档 = 新建 archived 会话行 + 批量插入消息副本（消息 id 重生成，与现用行不冲突）。

use rusqlite::{params, OptionalExtension};
use serde_json::Value;

use crate::commands::AppContext;
use crate::shared::dto::{ChatMessageDto, ChatMessageInput, ChatSessionDto};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::chapter;

/// 归档会话保留上限：查询侧裁剪，老会话留在库里不上抛。
const ARCHIVE_LIMIT: i64 = 20;

fn payload_text(payload: &Value) -> String {
    serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string())
}

impl AppContext {
    /// chat 入库都以 (book_id, chapter_id) 定位：章节必须存在且属于本书。
    fn ensure_chat_chapter(&self, book_id: &str, chapter_id: &str) -> AppResult<()> {
        let record = self
            .store
            .with_conn(|conn| chapter::find(conn, chapter_id))?
            .ok_or_else(|| AppError::NotFound(format!("章节 {chapter_id}")))?;
        if record.book_id != book_id {
            return Err(AppError::Validation("章节不属于这本书".to_string()));
        }
        Ok(())
    }

    /// 会话列表：现用会话在前（无则缺），归档行按归档时间新到旧，最多 ARCHIVE_LIMIT 条。
    pub fn list_chat_sessions(
        &self,
        book_id: &str,
        chapter_id: &str,
    ) -> AppResult<Vec<ChatSessionDto>> {
        self.ensure_chat_chapter(book_id, chapter_id)?;
        self.store.with_conn(|conn| {
            let map = |row: &rusqlite::Row<'_>| -> rusqlite::Result<ChatSessionDto> {
                Ok(ChatSessionDto {
                    id: row.get(0)?,
                    book_id: row.get(1)?,
                    chapter_id: row.get(2)?,
                    archived_at: row.get(3)?,
                    created_at: row.get(4)?,
                    updated_at: row.get(5)?,
                })
            };
            let mut stmt = conn.prepare(
                "SELECT id, book_id, chapter_id, archived_at, created_at, updated_at
                   FROM chat_session
                  WHERE book_id = ?1 AND chapter_id = ?2 AND archived_at IS NULL",
            )?;
            let current = stmt
                .query_row(params![book_id, chapter_id], map)
                .optional()?;
            let mut stmt = conn.prepare(
                "SELECT id, book_id, chapter_id, archived_at, created_at, updated_at
                   FROM chat_session
                  WHERE book_id = ?1 AND chapter_id = ?2 AND archived_at IS NOT NULL
                  ORDER BY archived_at DESC
                  LIMIT ?3",
            )?;
            let archived = stmt
                .query_map(params![book_id, chapter_id, ARCHIVE_LIMIT], map)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(current.into_iter().chain(archived).collect())
        })
    }

    pub fn list_chat_messages(&self, session_id: &str) -> AppResult<Vec<ChatMessageDto>> {
        self.store.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, session_id, role, content, payload, created_at, updated_at
                   FROM chat_message WHERE session_id = ?1
                  ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt
                .query_map(params![session_id], |row| {
                    let payload: String = row.get(4)?;
                    Ok(ChatMessageDto {
                        id: row.get(0)?,
                        session_id: row.get(1)?,
                        role: row.get(2)?,
                        content: row.get(3)?,
                        payload: serde_json::from_str(&payload).unwrap_or(Value::Null),
                        created_at: row.get(5)?,
                        updated_at: row.get(6)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
    }

    /// 现用会话整段落盘：会话行无则建，消息逐条 upsert，再删掉不在本次清单里的旧行。
    pub fn save_chat_messages(
        &self,
        book_id: &str,
        chapter_id: &str,
        session_id: &str,
        messages: &[ChatMessageInput],
    ) -> AppResult<()> {
        self.ensure_chat_chapter(book_id, chapter_id)?;
        let now = now_iso();
        self.store.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO chat_session (id, book_id, chapter_id, archived_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, NULL, ?4, ?4)
                 ON CONFLICT(id) DO UPDATE SET updated_at = excluded.updated_at",
                params![session_id, book_id, chapter_id, now],
            )?;
            for message in messages {
                tx.execute(
                    "INSERT INTO chat_message (id, session_id, role, content, payload, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
                     ON CONFLICT(id) DO UPDATE SET
                        role = excluded.role,
                        content = excluded.content,
                        payload = excluded.payload,
                        updated_at = excluded.updated_at",
                    params![
                        message.id,
                        session_id,
                        message.role,
                        message.content,
                        payload_text(&message.payload),
                        now
                    ],
                )?;
            }
            // 删多余消息：不在本次清单里的旧行清掉（新会话清空、消息减少都走这里）。
            let ids: Vec<&str> = messages.iter().map(|message| message.id.as_str()).collect();
            if ids.is_empty() {
                tx.execute("DELETE FROM chat_message WHERE session_id = ?1", params![session_id])?;
            } else {
                let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
                let mut bind: Vec<&str> = vec![session_id];
                bind.extend(ids);
                tx.execute(
                    &format!(
                        "DELETE FROM chat_message WHERE session_id = ?1 AND id NOT IN ({placeholders})"
                    ),
                    rusqlite::params_from_iter(bind),
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// 新会话归档：新建 archived 会话行 + 批量插入消息副本。
    /// 消息 id 重生成（现用会话仍持有原 id 行）；archived_at 由调用方给
    /// （localStorage 迁移带档案时间戳，运行时归档传 None 取当前时刻）。
    pub fn archive_chat_conversation(
        &self,
        book_id: &str,
        chapter_id: &str,
        archived_at: Option<String>,
        messages: &[ChatMessageInput],
    ) -> AppResult<()> {
        self.ensure_chat_chapter(book_id, chapter_id)?;
        let now = now_iso();
        let archived_at = archived_at.unwrap_or_else(now_iso);
        let session_id = uuid::Uuid::new_v4().to_string();
        self.store.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO chat_session (id, book_id, chapter_id, archived_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?4)",
                params![session_id, book_id, chapter_id, archived_at, now],
            )?;
            for message in messages {
                tx.execute(
                    "INSERT INTO chat_message (id, session_id, role, content, payload, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                    params![
                        uuid::Uuid::new_v4().to_string(),
                        session_id,
                        message.role,
                        message.content,
                        payload_text(&message.payload),
                        archived_at
                    ],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::secrets::{MemorySecretStore, SecretStore};
    use crate::store::{book, Store};
    use std::sync::Arc;

    fn ctx() -> AppContext {
        let store = Store::open_in_memory().expect("内存库");
        AppContext::from_parts(
            store,
            Arc::new(MemorySecretStore::default()) as Arc<dyn SecretStore>,
            std::env::temp_dir(),
        )
    }

    fn seed_book_chapter(ctx: &AppContext) {
        let now = now_iso();
        ctx.store
            .with_conn(|conn| {
                book::insert(
                    conn,
                    &book::BookRecord {
                        id: "b1".to_string(),
                        title: "测试书".to_string(),
                        subtitle: None,
                        synopsis: None,
                        status: "draft".to_string(),
                        created_at: now.clone(),
                        updated_at: now.clone(),
                    },
                )?;
                chapter::insert(
                    conn,
                    &chapter::ChapterRecord {
                        id: "c1".to_string(),
                        book_id: "b1".to_string(),
                        title: "第一章".to_string(),
                        order_index: 0,
                        content: String::new(),
                        word_count: 0,
                        status: "draft".to_string(),
                        created_at: now.clone(),
                        updated_at: now,
                    },
                )
            })
            .expect("建书与章");
    }

    fn message(id: &str, content: &str) -> ChatMessageInput {
        ChatMessageInput {
            id: id.to_string(),
            role: if id.starts_with('u') { "user" } else { "assistant" }.to_string(),
            content: content.to_string(),
            payload: serde_json::json!({ "steps": [{ "kind": "tool", "label": "search" }] }),
        }
    }

    #[test]
    fn save_list_archive_chat_roundtrip() {
        let ctx = ctx();
        seed_book_chapter(&ctx);

        // 首次保存：无会话则建，消息入库。
        ctx.save_chat_messages(
            "b1",
            "c1",
            "s1",
            &[message("u1", "你好"), message("a1", "在的")],
        )
        .expect("保存消息");
        let sessions = ctx.list_chat_sessions("b1", "c1").expect("列会话");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, "s1");
        assert!(sessions[0].archived_at.is_none());
        let rows = ctx.list_chat_messages("s1").expect("列消息");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "u1");
        assert_eq!(rows[0].payload["steps"][0]["label"], "search");

        // 再次保存（消息变少）：多余消息被清掉。
        ctx.save_chat_messages("b1", "c1", "s1", &[message("u1", "你好")]).expect("覆写消息");
        assert_eq!(ctx.list_chat_messages("s1").expect("列消息").len(), 1);

        // 归档：新建 archived 会话行（消息 id 重生成），现用会话不受影响。
        ctx.archive_chat_conversation("b1", "c1", None, &[message("u1", "你好"), message("a1", "在的")])
            .expect("归档");
        let sessions = ctx.list_chat_sessions("b1", "c1").expect("列会话");
        assert_eq!(sessions.len(), 2);
        let archived = sessions.iter().find(|s| s.id != "s1").expect("归档行");
        assert!(archived.archived_at.is_some());
        assert_eq!(ctx.list_chat_messages("s1").expect("现用消息").len(), 1);

        // 现用会话写空：消息清空，会话行保留。
        ctx.save_chat_messages("b1", "c1", "s1", &[]).expect("清空");
        assert!(ctx.list_chat_messages("s1").expect("列消息").is_empty());

        // 章节/书不匹配直接报错。
        assert!(ctx.save_chat_messages("b1", "别的章", "s1", &[]).is_err());
        assert!(ctx.save_chat_messages("别的书", "c1", "s1", &[]).is_err());
    }

    #[test]
    fn setting_roundtrip_and_delete() {
        let ctx = ctx();
        ctx.set_setting("studio-theme-mode", Some("dark")).expect("写入偏好");
        assert_eq!(ctx.get_setting("studio-theme-mode").expect("读取偏好"), Some("dark".to_string()));
        ctx.set_setting("studio-theme-mode", Some("light")).expect("覆写偏好");
        assert_eq!(ctx.get_setting("studio-theme-mode").expect("读取偏好"), Some("light".to_string()));
        ctx.set_setting("studio-theme-mode", None).expect("删除偏好");
        assert_eq!(ctx.get_setting("studio-theme-mode").expect("读取偏好"), None);
    }
}
