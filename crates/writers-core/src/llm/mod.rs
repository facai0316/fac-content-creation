//! llm：provider 适配层。业务层只依赖 `ModelGateway` trait，方便换供应商与单测替身。

pub mod genai;
pub mod secrets;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::shared::dto::RemoteModelDto;
use crate::shared::error::AppResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    System,
    User,
    Assistant,
    /// 工具结果消息（对应某次原生工具调用）。
    Tool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
    /// Assistant 消息携带的原生工具调用（多轮回传给模型时使用）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCallOut>,
    /// Tool 消息对应的调用 id。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: Role::System,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    /// 带原生工具调用的助手消息（回传轮）。
    pub fn assistant_with_tool_calls(content: impl Into<String>, tool_calls: Vec<ToolCallOut>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
            tool_calls,
            tool_call_id: None,
        }
    }

    /// 工具结果消息：与调用 id 关联。
    pub fn tool_response(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: Role::Tool,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
        }
    }
}

/// 模型通过原生工具通道发起的调用。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallOut {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// 注册给模型的原生工具定义（function calling 通道）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    /// JSON Schema parameters。
    pub parameters: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    pub model: String,
    pub temperature: f64,
    pub messages: Vec<ChatMessage>,
    /// 原生工具列表；空表示不启用 function calling。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolDef>,
    /// 流式读取期间的取消标记：gateway 在事件间隙轮询它，断流停摆时取消也能生效。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel: Option<Arc<AtomicBool>>,
    /// 思考档位：None 跟随模型默认；"off"/"low"/"medium"/"high" 映射为
    /// reasoning_effort 与 extra_body(thinking) 双通道（供应商取其认识的那个）。
    pub thinking_effort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatResponse {
    pub content: String,
    /// 原生工具通道返回的调用（与 content 相互独立）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCallOut>,
    pub prompt_tokens: Option<u32>,
    pub completion_tokens: Option<u32>,
}

/// 所有供应商适配器实现这个 trait；测试用内存实现替换。
pub trait ModelGateway: Send + Sync {
    fn chat(&self, request: ChatRequest) -> AppResult<ChatResponse>;

    /// 流式调用：正文增量走 `on_delta`（返回 `false` 表示上层要求中断，
    /// 实现应停止读取并返回已累积的内容）；推理增量走 `on_reasoning`；
    /// 工具入参流式增量走 `on_tool_args`（call_id / 工具名 / 截至目前的
    /// 累计入参 JSON——供应商支持入参流式时逐段触发，name 在首个含名增量
    /// 前可能为空）。原生工具调用的完整入参仍在返回的
    /// `ChatResponse.tool_calls` 里，`on_tool_args` 只用于展示侧流式预览。
    fn chat_stream(
        &self,
        request: ChatRequest,
        on_delta: &mut dyn FnMut(&str) -> bool,
        _on_reasoning: &mut dyn FnMut(&str),
        _on_tool_args: &mut dyn FnMut(&str, &str, &str),
    ) -> AppResult<ChatResponse> {
        let response = self.chat(request)?;
        on_delta(&response.content);
        Ok(response)
    }

    fn list_models(&self) -> AppResult<Vec<RemoteModelDto>>;
}

/// `Arc<dyn ModelGateway>` 本身也是网关：trait object 无法直接放进
/// `AgentService<G>` 的泛型位（非 Sized）， Arc 包装让它可以被共享与克隆
/// （写作编排 Agent 复用 discuss 槽位网关，ADR 0008）。
impl ModelGateway for Arc<dyn ModelGateway> {
    fn chat(&self, request: ChatRequest) -> AppResult<ChatResponse> {
        self.as_ref().chat(request)
    }

    fn chat_stream(
        &self,
        request: ChatRequest,
        on_delta: &mut dyn FnMut(&str) -> bool,
        on_reasoning: &mut dyn FnMut(&str),
        on_tool_args: &mut dyn FnMut(&str, &str, &str),
    ) -> AppResult<ChatResponse> {
        self.as_ref()
            .chat_stream(request, on_delta, on_reasoning, on_tool_args)
    }

    fn list_models(&self) -> AppResult<Vec<RemoteModelDto>> {
        self.as_ref().list_models()
    }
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

/// 按上下文窗口裁剪历史：保留 system 与最新消息，从最旧的轮次开始丢。
/// assistant 的工具调用与其后的 Tool 结果是原子组，成对丢弃——单丢一边
/// 会产生孤儿 tool 消息，OpenAI 兼容协议会直接 400。
pub fn fit_context(messages: Vec<ChatMessage>, context_window: i64) -> Vec<ChatMessage> {
    let budget = (context_window.max(1_000) as f64 * 0.8) as usize;
    let total: usize = messages.iter().map(|m| estimate_tokens(&m.content)).sum();
    if total <= budget {
        return messages;
    }
    // 切分成原子组：带 tool_calls 的 assistant 与其后连续的 Tool 结果为一组，其余各自一组。
    let mut groups: Vec<(usize, usize)> = Vec::new();
    let mut idx = 0;
    while idx < messages.len() {
        if messages[idx].role == Role::Assistant && !messages[idx].tool_calls.is_empty() {
            let start = idx;
            idx += 1;
            while idx < messages.len() && messages[idx].role == Role::Tool {
                idx += 1;
            }
            groups.push((start, idx));
        } else {
            idx += 1;
            groups.push((idx - 1, idx));
        }
    }
    // 从最旧的组开始丢（System 永不丢），回到预算内后整段保留。
    let mut acc = total;
    let mut kept: Vec<ChatMessage> = Vec::new();
    for (start, end) in &groups {
        let group_tokens: usize = messages[*start..*end]
            .iter()
            .map(|m| estimate_tokens(&m.content))
            .sum();
        let droppable = messages[*start].role != Role::System;
        if droppable && acc > budget {
            acc = acc.saturating_sub(group_tokens);
            continue;
        }
        kept.extend_from_slice(&messages[*start..*end]);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool_call(id: &str) -> ToolCallOut {
        ToolCallOut {
            id: id.to_string(),
            name: "echo".to_string(),
            arguments: json!({}),
        }
    }

    fn tokens_of(messages: &[ChatMessage]) -> usize {
        messages.iter().map(|m| estimate_tokens(&m.content)).sum()
    }

    /// 裁剪结果必须满足：每条 Tool 消息前面紧邻着携带其 call id 的 assistant。
    fn no_orphan_tools(messages: &[ChatMessage]) -> bool {
        for (index, message) in messages.iter().enumerate() {
            if message.role != Role::Tool {
                continue;
            }
            let prev = messages[..index]
                .iter()
                .rev()
                .find(|m| m.role == Role::Assistant);
            match prev {
                Some(prev) if prev.tool_calls.iter().any(|call| {
                    Some(&call.id) == message.tool_call_id.as_ref()
                }) => {}
                _ => return false,
            }
        }
        true
    }

    fn big(text: &str) -> String {
        text.repeat(200)
    }

    #[test]
    fn under_budget_is_returned_unchanged() {
        let messages = vec![
            ChatMessage::system("sys"),
            ChatMessage::user("写一句"),
        ];
        let kept = fit_context(messages.clone(), 32_000);
        assert_eq!(kept.len(), messages.len());
    }

    #[test]
    fn tool_call_and_result_are_dropped_together() {
        let messages = vec![
            ChatMessage::system("系统提示"),
            ChatMessage::user(big("最早的旧问题")),
            ChatMessage::assistant_with_tool_calls(String::new(), vec![tool_call("call-1")]),
            ChatMessage::tool_response("call-1", big("很长的工具结果")),
            ChatMessage::user("请继续回答"),
        ];
        let kept = fit_context(messages, 2_000);
        assert!(no_orphan_tools(&kept), "不允许出现孤儿 tool 消息");
        // 预算恢复：裁剪后总 token 不超过预算。
        assert!(tokens_of(&kept) <= (2_000_f64 * 0.8) as usize);
    }

    #[test]
    fn oldest_groups_drop_first_and_system_stays() {
        let messages = vec![
            ChatMessage::system("系统提示"),
            ChatMessage::user(format!("第一轮旧问题{}", "长".repeat(3_000))),
            ChatMessage::assistant("旧回答"),
            ChatMessage::user("新问题"),
        ];
        let kept = fit_context(messages, 2_000);
        assert_eq!(kept[0].content, "系统提示");
        assert_eq!(kept.last().expect("保留最新").content, "新问题");
        assert!(!kept.iter().any(|m| m.content.contains("第一轮旧问题")));
    }
}
