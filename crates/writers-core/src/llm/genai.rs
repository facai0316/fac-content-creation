//! genai 适配器：所有供应商协议下沉 genai crate，不自建协议栈。
//!
//! provider.kind 即 genai 命名空间（"deepseek" / "anthropic" / "zai" / "ollama" 等），
//! 请求模型串组装为 `{namespace}::{model}`；旧数据的 "openai-compatible" 在
//! gateway_for 处映射为 "openai" 命名空间 + 显式端点。base_url 留空时使用
//! genai 内置的适配器默认端点；API Key 来自 SQLite 加密存储（BYOK）。
//! genai 是 async 库，同步业务层通过 [`block_on`] 桥接。

use std::sync::OnceLock;

use genai::chat::{
    ChatOptions, ChatRequest as GenaiChatRequest, ChatRole, ChatStreamEvent, ContentPart, Tool,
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
            base_url: base_url
                .map(|url| url.trim().trim_end_matches('/').to_string())
                .filter(|url| !url.is_empty()),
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
    match error {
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
    }
}

impl ModelGateway for GenaiGateway {
    fn chat(&self, request: ChatRequest) -> AppResult<ChatResponse> {
        let target = self.resolve_target(&request.model)?;
        let genai_request = Self::build_request(&request);
        let options = ChatOptions::default().with_capture_content(true);
        let response = block_on(self.client.exec_chat(target, genai_request, Some(&options)))
            .map_err(map_error)?;
        let usage = &response.usage;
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
    ) -> AppResult<ChatResponse> {
        let target = self.resolve_target(&request.model)?;
        let genai_request = Self::build_request(&request);
        let options = ChatOptions::default()
            .with_capture_content(true)
            .with_capture_tool_calls(true)
            .with_capture_usage(true);
        let response =
            block_on(self.client.exec_chat_stream(target, genai_request, Some(&options)))
                .map_err(map_error)?;

        let mut stream = response.stream;
        block_on(async {
            use futures::StreamExt;
            loop {
                let event = match stream.next().await {
                    Some(Ok(event)) => event,
                    Some(Err(error)) => return Err(map_error(error)),
                    None => break,
                };
                match event {
                    ChatStreamEvent::Chunk(chunk) => {
                        if !on_delta(&chunk.content) {
                            // 上层要求中断：停止读取，保留已累积内容
                            break;
                        }
                    }
                    ChatStreamEvent::End(end) => {
                        let usage = end.captured_usage.as_ref();
                        return Ok(ChatResponse {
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
                        });
                    }
                    ChatStreamEvent::ReasoningChunk(chunk) => {
                        // 推理模型的思考增量走独立回调，不进正文。
                        on_reasoning(&chunk.content);
                    }
                    // Start / ThoughtSignatureChunk / ToolCallChunk / Heartbeat：忽略
                    _ => {}
                }
            }
            // 无 End 事件（中断或流异常结束）：内容以外层聚合为准，这里返回空占位
            Ok(ChatResponse {
                content: String::new(),
                tool_calls: Vec::new(),
                prompt_tokens: None,
                completion_tokens: None,
            })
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
