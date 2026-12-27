//! genai 适配器：所有供应商协议下沉 genai crate，不自建协议栈。
//!
//! provider.kind 即 genai 命名空间（"deepseek" / "anthropic" / "zai" / "ollama" 等），
//! 请求模型串组装为 `{namespace}::{model}`；旧数据的 "openai-compatible" 在
//! gateway_for 处映射为 "openai" 命名空间 + 显式端点。base_url 留空时使用
//! genai 内置的适配器默认端点；API Key 来自 SQLite 加密存储（BYOK）。
//! genai 是 async 库，同步业务层通过 [`block_on`] 桥接。

use std::sync::atomic::Ordering;
use std::sync::OnceLock;
use std::time::Duration;

use genai::chat::{
    ChatOptions, ChatRequest as GenaiChatRequest, ChatRole, ChatStreamEvent, ContentPart, ReasoningEffort, Tool,
    ToolCall as GenaiToolCall, ToolResponse,
};
use genai::resolver::{AuthData, Endpoint, ProviderConfig};
use genai::{Client, ServiceTarget};

use crate::llm::{ChatRequest, ChatResponse, ModelGateway, Role, ToolCallOut};
use crate::shared::dto::RemoteModelDto;
use crate::shared::error::{AppError, AppResult};

/// 请求拉模型列表时用的占位模型名（命名空间解析只看前缀，不发生对话请求）。
const MODEL_LIST_HINT: &str = "list";

pub struct GenaiGateway {
    client: Client,
    namespace: String,
    base_url: Option<String>,
    api_key: String,
}

impl GenaiGateway {
    /// namespace：genai 命名空间（如 "deepseek"、"openai"、"zai_coding"）。
    /// base_url：None / 空串 → genai 适配器默认端点。
    pub fn new(namespace: String, base_url: Option<String>, api_key: String) -> Self {
        Self {
            client: Client::builder()
                .build()
                .expect("genai client 初始化失败"),
            namespace,
            // genai 的 openai 适配器用 Url::join 拼 chat/completions——相对路径
            // 会替换 base 的最后一段，尾斜杠必须保留（补齐而非剪掉），
            // 否则 ".../api/v3" 会被拼成 ".../api/chat/completions"。
            base_url: base_url
                .map(|url| url.trim().trim_end_matches('/').to_string())
                .filter(|url| !url.is_empty())
                .map(|url| format!("{url}/")),
            api_key: api_key.trim().to_string(),
        }
    }

    fn model_string(&self, model: &str) -> String {
        format!("{}::{}", self.namespace, model)
    }

    /// 组装 ServiceTarget：先按命名空间走 genai 默认解析（适配器 + 默认端点 + 默认鉴权），
    /// 再用用户配置覆写端点与鉴权（BYOW：Key 永远来自数据库，不走环境变量）。
    fn resolve_target(&self, model: &str) -> AppResult<ServiceTarget> {
        let mut target = block_on(
            self.client
                .resolve_service_target(self.model_string(model)),
        )
        .map_err(map_error)?;
        if let Some(url) = &self.base_url {
            target.endpoint = Endpoint::from_owned(url.clone());
        }
        target.auth = if self.api_key.is_empty() {
            AuthData::None
        } else {
            AuthData::from_single(self.api_key.clone())
        };
        Ok(target)
    }

    /// 组装 genai 请求：角色映射 + 原生工具定义/调用/结果走各自的结构化通道。
    fn build_request(request: &ChatRequest) -> GenaiChatRequest {
        let mut builder = GenaiChatRequest::from_messages(
            request
                .messages
                .iter()
                .map(|m| {
                    let content = match m.role {
                        Role::Assistant if !m.tool_calls.is_empty() => {
                            // 助手消息带原生工具调用：文本与调用各自成为 content part。
                            let mut parts = Vec::new();
                            if !m.content.is_empty() {
                                parts.push(ContentPart::Text(m.content.clone()));
                            }
                            for call in &m.tool_calls {
                                parts.push(ContentPart::ToolCall(GenaiToolCall {
                                    call_id: call.id.clone(),
                                    fn_name: call.name.clone(),
                                    fn_arguments: call.arguments.clone(),
                                    thought_signatures: None,
                                }));
                            }
                            genai::chat::ChatMessage {
                                role: ChatRole::Assistant,
                                content: parts.into(),
                                options: None,
                            }
                        }
                        Role::Tool => {
                            // 工具结果：按调用 id 关联回传。
                            genai::chat::ChatMessage::from(ToolResponse::new(
                                m.tool_call_id.clone().unwrap_or_default(),
                                m.content.clone(),
                            ))
                        }
                        _ => genai::chat::ChatMessage::new(
                            match m.role {
                                Role::System => ChatRole::System,
                                Role::User => ChatRole::User,
                                Role::Assistant => ChatRole::Assistant,
                                Role::Tool => ChatRole::Tool,
                            },
                            m.content.clone(),
                        ),
                    };
                    content
                })
                .collect::<Vec<_>>(),
        );
        if !request.tools.is_empty() {
            builder = builder.with_tools(request.tools.iter().map(|tool| {
                Tool::new(tool.name.clone())
                    .with_description(tool.description.clone())
                    .with_schema(tool.parameters.clone())
            }));
        }
        builder
    }
}

/// 在阻塞线程上执行 genai 的 async 调用：
/// - 已带 runtime 上下文（Tauri async 命令的 spawn_blocking 线程 / 测试线程）→ 借当前 runtime；
/// - 纯同步上下文（tauri sync 命令主线程）→ 共享的后台 runtime。
fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        return handle.block_on(fut);
    }
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio 后台 runtime 初始化失败")
    });
    runtime.block_on(fut)
}

/// genai 错误 → 领域错误：401/403 归为 Key 问题，前端据此引导重新填 Key。
fn map_error(error: genai::Error) -> AppError {
    let mapped = match error {
        genai::Error::HttpError { status, body, .. } => {
            let detail = body.chars().take(400).collect::<String>();
            let code = status.as_u16();
            if code == 401 || code == 403 {
                AppError::InvalidKey(format!("HTTP {code}：{detail}"))
            } else {
                AppError::Provider(format!("HTTP {code}：{detail}"))
            }
        }
        genai::Error::WebStream { cause, .. } => AppError::Network(cause),
        genai::Error::WebAdapterCall { webc_error, .. } => {
            AppError::Network(webc_error.to_string())
        }
        genai::Error::WebModelCall { webc_error, .. } => {
            AppError::Network(webc_error.to_string())
        }
        other => AppError::Provider(other.to_string()),
    };
    tracing::error!(code = mapped.code(), detail = %mapped, "LLM 调用出错");
    mapped
}

/// 思考档位 → ChatOptions：双通道下发——`reasoning_effort` 走 OpenAI 标准
/// 字段，`extra_body(thinking)` 走 GLM/火山方舟开关；供应商各取其认识的那个，
/// 双发让同一档位在不同供应商上都有机会生效。None = 跟随模型默认，不发参数。
fn apply_thinking_effort(options: ChatOptions, effort: Option<&str>) -> ChatOptions {
    match effort {
        Some("off") => options
            .with_reasoning_effort(ReasoningEffort::Zero)
            .with_extra_body(serde_json::json!({"thinking": {"type": "disabled"}})),
        Some("low") => options
            .with_reasoning_effort(ReasoningEffort::Low)
            .with_extra_body(serde_json::json!({"thinking": {"type": "enabled"}})),
        Some("medium") => options
            .with_reasoning_effort(ReasoningEffort::Medium)
            .with_extra_body(serde_json::json!({"thinking": {"type": "enabled"}})),
        Some("high") => options
            .with_reasoning_effort(ReasoningEffort::High)
            .with_extra_body(serde_json::json!({"thinking": {"type": "enabled"}})),
        _ => options,
    }
}

impl ModelGateway for GenaiGateway {
    fn chat(&self, request: ChatRequest) -> AppResult<ChatResponse> {
        let target = self.resolve_target(&request.model)?;
        let genai_request = Self::build_request(&request);
        let options =
            apply_thinking_effort(ChatOptions::default().with_capture_content(true), request.thinking_effort.as_deref());
        // 非流式没有事件可观察，给总时长上限：上游挂起时设定提取/作战图
        // 也不至于无限期阻塞（spawn_blocking 线程被占死）。
        const CHAT_TOTAL_TIMEOUT: Duration = Duration::from_secs(300);
        tracing::info!(model = %request.model, "LLM 非流式请求开始");
        let response = match block_on(tokio::time::timeout(
            CHAT_TOTAL_TIMEOUT,
            self.client.exec_chat(target, genai_request, Some(&options)),
        )) {
            Ok(result) => result.map_err(map_error)?,
            Err(_) => {
                tracing::error!(
                    model = %request.model,
                    timeout_secs = CHAT_TOTAL_TIMEOUT.as_secs(),
                    "LLM 非流式请求总超时"
                );
                return Err(AppError::Network(format!(
                    "模型调用超过 {} 秒无响应",
                    CHAT_TOTAL_TIMEOUT.as_secs()
                )));
            }
        };
        let usage = &response.usage;
        tracing::info!(
            model = %request.model,
            content_chars = response.first_text().map(|t| t.chars().count()).unwrap_or(0),
            "LLM 非流式请求结束"
        );
        Ok(ChatResponse {
            content: response.first_text().unwrap_or_default().to_string(),
            tool_calls: response
                .tool_calls()
                .into_iter()
                .map(|call| ToolCallOut {
                    id: call.call_id.clone(),
                    name: call.fn_name.clone(),
                    arguments: call.fn_arguments.clone(),
                })
                .collect(),
            prompt_tokens: usage.prompt_tokens.map(|v| v.max(0) as u32),
            completion_tokens: usage.completion_tokens.map(|v| v.max(0) as u32),
        })
    }

    fn chat_stream(
        &self,
        request: ChatRequest,
        on_delta: &mut dyn FnMut(&str) -> bool,
        on_reasoning: &mut dyn FnMut(&str),
        on_tool_args: &mut dyn FnMut(&str, &str, &str),
    ) -> AppResult<ChatResponse> {
        let target = self.resolve_target(&request.model)?;
        let genai_request = Self::build_request(&request);
        // 流超时只兜底真正的断流停摆：header 是连接+响应头预算，read 是
        // 相邻帧之间的空闲预算（心跳与思考增量都会重置它），不是总时长。
        const STREAM_HEADER_TIMEOUT: Duration = Duration::from_secs(30);
        const STREAM_READ_TIMEOUT: Duration = Duration::from_secs(120);
        // 事件级空闲超时：心跳等原始帧会不断重置传输层读超时，但解析不出
        // 事件就等于没有进展——空闲超过预算即判为停摆，报错交由前端重试。
        const EVENT_IDLE_TIMEOUT: Duration = Duration::from_secs(120);
        let options = apply_thinking_effort(
            ChatOptions::default()
                .with_capture_content(true)
                .with_capture_tool_calls(true)
                .with_capture_usage(true)
                .with_stream_header_timeout(STREAM_HEADER_TIMEOUT)
                .with_stream_read_timeout(STREAM_READ_TIMEOUT),
            request.thinking_effort.as_deref(),
        );
        let response =
            block_on(self.client.exec_chat_stream(target, genai_request, Some(&options)))
                .map_err(map_error)?;

        let mut stream = response.stream;
        let cancel = request.cancel.clone();
        let started = std::time::Instant::now();
        tracing::info!(
            model = %request.model,
            messages = request.messages.len(),
            tools = request.tools.len(),
            "LLM 流式请求开始"
        );
        block_on(async move {
            use futures::StreamExt;
            let mut first_logged = false;
            let mut reasoning_count = 0u32;
            let mut chunk_count = 0u32;
            let mut tool_count = 0u32;
            // 无内容事件计数：心跳 / Start / 签名帧解析得出但不含任何正文，
            // 上游挂起却持续保活时它们会一直到达——复盘日志里据此区分
            // 「连接活着但模型无输出」与「连接彻底断了」。
            let mut ignored_events = 0u64;
            // 内容进度时钟：只有承载内容的事件（正文/推理/工具入参）才重置，
            // 心跳类不算进展——否则上游挂起 + 心跳保活会变成永久挂死（实测复现过）。
            let mut progress_deadline =
                tokio::time::Instant::now() + EVENT_IDLE_TIMEOUT;
            // 取消轮询：事件间隙每 300ms 查一次标记，断流停摆时 stop 也能生效。
            let mut cancel_check = tokio::time::interval(Duration::from_millis(300));
            cancel_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            cancel_check.tick().await;
            let mut cancelled = false;
            let outcome: Option<AppResult<ChatResponse>> = loop {
                let event = tokio::select! {
                    _ = cancel_check.tick() => {
                        if cancel.as_ref().is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                            cancelled = true;
                            break None;
                        }
                        continue;
                    }
                    _ = tokio::time::sleep_until(progress_deadline) => {
                        tracing::error!(
                            model = %request.model,
                            elapsed_ms = started.elapsed().as_millis() as u64,
                            idle_timeout_secs = EVENT_IDLE_TIMEOUT.as_secs(),
                            ignored_events,
                            reasoning_chunks = reasoning_count,
                            content_chunks = chunk_count,
                            tool_chunks = tool_count,
                            "流内容空闲超时：预算内没有任何正文/推理/工具事件，判为上游停摆"
                        );
                        break Some(Err(AppError::Network(format!(
                            "流超过 {} 秒没有收到任何内容（模型无输出，期间 {} 个保活帧不算进展），连接已停摆",
                            EVENT_IDLE_TIMEOUT.as_secs(),
                            ignored_events
                        ))));
                    }
                    event = stream.next() => match event {
                        Some(Ok(event)) => event,
                        Some(Err(error)) => break Some(Err(map_error(error))),
                        None => break None,
                    },
                };
                if !first_logged {
                    first_logged = true;
                    tracing::info!(
                        model = %request.model,
                        first_event_ms = started.elapsed().as_millis() as u64,
                        "LLM 流收到首个事件"
                    );
                }
                match event {
                    ChatStreamEvent::Chunk(chunk) => {
                        chunk_count += 1;
                        progress_deadline =
                            tokio::time::Instant::now() + EVENT_IDLE_TIMEOUT;
                        if !on_delta(&chunk.content) {
                            // 上层要求中断：停止读取，保留已累积内容
                            cancelled = true;
                            break None;
                        }
                    }
                    ChatStreamEvent::End(end) => {
                        let usage = end.captured_usage.as_ref();
                        tracing::info!(
                            model = %request.model,
                            elapsed_ms = started.elapsed().as_millis() as u64,
                            reasoning_chunks = reasoning_count,
                            content_chunks = chunk_count,
                            tool_chunks = tool_count,
                            ignored_events,
                            prompt_tokens = usage.and_then(|u| u.prompt_tokens),
                            completion_tokens = usage.and_then(|u| u.completion_tokens),
                            "LLM 流正常结束（收到 End 事件）"
                        );
                        break Some(Ok(ChatResponse {
                            content: end
                                .captured_first_text()
                                .unwrap_or_default()
                                .to_string(),
                            tool_calls: end
                                .captured_tool_calls()
                                .into_iter()
                                .flatten()
                                .map(|call| ToolCallOut {
                                    id: call.call_id.clone(),
                                    name: call.fn_name.clone(),
                                    arguments: call.fn_arguments.clone(),
                                })
                                .collect(),
                            prompt_tokens: usage.and_then(|u| u.prompt_tokens)
                                .map(|v| v.max(0) as u32),
                            completion_tokens: usage.and_then(|u| u.completion_tokens)
                                .map(|v| v.max(0) as u32),
                        }));
                    }
                    ChatStreamEvent::ReasoningChunk(chunk) => {
                        reasoning_count += 1;
                        progress_deadline =
                            tokio::time::Instant::now() + EVENT_IDLE_TIMEOUT;
                        // 推理模型的思考增量走独立回调，不进正文。
                        on_reasoning(&chunk.content);
                    }
                    ChatStreamEvent::ToolCallChunk(chunk) => {
                        tool_count += 1;
                        progress_deadline =
                            tokio::time::Instant::now() + EVENT_IDLE_TIMEOUT;
                        // capture_tool_calls 开启时 chunk.fn_arguments 是截至目前的
                        // 累计入参 JSON 字符串（供应商支持入参流式才逐段触发）。
                        // name 在首个含名增量前可能为空串，原样上交由上层聚合。
                        if let Some(args) = chunk.tool_call.fn_arguments.as_str() {
                            on_tool_args(
                                &chunk.tool_call.call_id,
                                &chunk.tool_call.fn_name,
                                args,
                            );
                        }
                    }
                    // Start / ThoughtSignatureChunk / Heartbeat：不含内容，只计数
                    _ => {
                        ignored_events += 1;
                    }
                }
            };
            match outcome {
                Some(result) => result,
                // 无 End 事件（取消或流异常结束）：内容以外层聚合为准，空占位。
                None => {
                    if cancelled {
                        tracing::info!(
                            model = %request.model,
                            elapsed_ms = started.elapsed().as_millis() as u64,
                            reasoning_chunks = reasoning_count,
                            content_chunks = chunk_count,
                            tool_chunks = tool_count,
                            "LLM 流被用户取消"
                        );
                    } else {
                        // 静默失败的关键特征：上游没有 End 事件就结束（非取消），
                        // 这里返回 Ok(空响应)，编排层视为空最终回答。复盘卡死/空回复
                        // 时优先对照本条日志与相邻的 react 轮次记录。
                        tracing::warn!(
                            model = %request.model,
                            elapsed_ms = started.elapsed().as_millis() as u64,
                            reasoning_chunks = reasoning_count,
                            content_chunks = chunk_count,
                            tool_chunks = tool_count,
                            "LLM 流提前断流：未收到 End 事件且非取消，返回空响应"
                        );
                    }
                    Ok(ChatResponse {
                        content: String::new(),
                        tool_calls: Vec::new(),
                        prompt_tokens: None,
                        completion_tokens: None,
                    })
                }
            }
        })
    }

    fn list_models(&self) -> AppResult<Vec<RemoteModelDto>> {
        let mut target = block_on(
            self.client
                .resolve_service_target(format!("{}::{MODEL_LIST_HINT}", self.namespace)),
        )
        .map_err(map_error)?;
        if let Some(url) = &self.base_url {
            target.endpoint = Endpoint::from_owned(url.clone());
        }
        target.auth = if self.api_key.is_empty() {
            AuthData::None
        } else {
            AuthData::from_single(self.api_key.clone())
        };
        let mut names = block_on(
            self.client
                .all_model_names(target.model.adapter_kind, ProviderConfig::from((Some(target.endpoint), Some(target.auth)))),
        )
        .map_err(map_error)?;
        names.sort();
        names.dedup();
        Ok(names
            .into_iter()
            .map(|id| RemoteModelDto {
                id,
                owned_by: None,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ChatMessage 组装：role 与内容逐条对齐。
    #[test]
    fn build_request_maps_roles() {
        use crate::llm::ChatMessage;
        let request = ChatRequest {
            model: "deepseek-chat".to_string(),
            temperature: 0.7,
            messages: vec![
                ChatMessage::system("你是写作助手"),
                ChatMessage::user("写一句开场"),
            ],
            tools: Vec::new(),
            cancel: None,
            thinking_effort: None,
        };
        let genai_request = GenaiGateway::build_request(&request);
        assert_eq!(genai_request.messages.len(), 2);
        assert!(matches!(
            genai_request.messages[0].role,
            genai::chat::ChatRole::System
        ));
        assert!(matches!(
            genai_request.messages[1].role,
            genai::chat::ChatRole::User
        ));
    }

    /// 401/403 → invalid_key，其余 → provider（与前端提示分支对齐）。
    #[test]
    fn http_status_maps_to_domain_errors() {
        use genai::Error as GenaiError;
        let http_error = |code: http::StatusCode| GenaiError::HttpError {
            status: code,
            canonical_reason: "err".to_string(),
            body: "boom".to_string(),
            headers: Box::default(),
        };
        assert_eq!(
            map_error(http_error(http::StatusCode::UNAUTHORIZED)).code(),
            "invalid_key"
        );
        assert_eq!(
            map_error(http_error(http::StatusCode::FORBIDDEN)).code(),
            "invalid_key"
        );
        assert_eq!(
            map_error(http_error(http::StatusCode::BAD_REQUEST)).code(),
            "provider"
        );
    }
}
