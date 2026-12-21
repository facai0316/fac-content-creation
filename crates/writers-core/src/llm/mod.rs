//! llm：provider 适配层。业务层只依赖 `ModelGateway` trait，方便换供应商与单测替身。

pub mod openai;
pub mod secrets;

use serde::{Deserialize, Serialize};

use crate::shared::dto::RemoteModelDto;
use crate::shared::error::AppResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    System,
    User,
    Assistant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: Role::System,
            content: content.into(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    pub model: String,
    pub temperature: f64,
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatResponse {
    pub content: String,
    pub prompt_tokens: Option<u32>,
    pub completion_tokens: Option<u32>,
}

/// 所有供应商适配器实现这个 trait；测试用内存实现替换。
pub trait ModelGateway: Send + Sync {
    fn chat(&self, request: ChatRequest) -> AppResult<ChatResponse>;

    /// 流式调用：每收到一个增量调用 `on_delta`；返回 `false` 表示上层要求中断，
    /// 实现应停止读取并返回已累积的内容（不当作错误）。
    fn chat_stream(
        &self,
        request: ChatRequest,
        on_delta: &mut dyn FnMut(&str) -> bool,
    ) -> AppResult<ChatResponse> {
        let response = self.chat(request)?;
        on_delta(&response.content);
        Ok(response)
    }

    fn list_models(&self) -> AppResult<Vec<RemoteModelDto>>;
}

/// 粗略 token 估算：CJK 约 1.6 字/token，拉丁按 4 字符/token。
pub fn estimate_tokens(text: &str) -> usize {
    let mut cjk = 0usize;
    let mut other = 0usize;
    for ch in text.chars() {
        if matches!(ch as u32, 0x4E00..=0x9FFF | 0x3040..=0x30FF | 0xAC00..=0xD7AF) {
            cjk += 1;
        } else {
            other += 1;
        }
    }
    (cjk as f64 / 1.6).ceil() as usize + (other as f64 / 4.0).ceil() as usize
}

/// 按上下文窗口裁剪历史：保留 system 与最新消息，从最旧的对话开始丢。
pub fn fit_context(messages: Vec<ChatMessage>, context_window: i64) -> Vec<ChatMessage> {
    let budget = (context_window.max(1_000) as f64 * 0.8) as usize;
    let mut total: usize = messages.iter().map(|m| estimate_tokens(&m.content)).sum();
    if total <= budget {
        return messages;
    }
    let mut kept: Vec<ChatMessage> = messages;
    let mut idx = 0;
    while total > budget && idx < kept.len() {
        let droppable = kept
            .get(idx)
            .map(|m| !matches!(m.role, Role::System))
            .unwrap_or(false);
        if droppable {
            total = total.saturating_sub(estimate_tokens(&kept[idx].content));
            kept.remove(idx);
        } else {
            idx += 1;
        }
    }
    kept
}
