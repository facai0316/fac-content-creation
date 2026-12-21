//! 事件名与事件载荷。
//!
//! Rust 侧只负责定义名称与结构，实际 emit 由 Tauri 层完成；前端按名称订阅。

use serde::{Deserialize, Serialize};

pub const BOOK_CREATED: &str = "book://created";
pub const BOOK_UPDATED: &str = "book://updated";
pub const BOOK_DELETED: &str = "book://deleted";
pub const PROVIDER_CHANGED: &str = "provider://changed";
/// 生成流式片段：`{ generationId, delta }`。
pub const AI_CHUNK: &str = "ai://chunk";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityChanged {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationChunk {
    pub generation_id: String,
    pub delta: String,
}
