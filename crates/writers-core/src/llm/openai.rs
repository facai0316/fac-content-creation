//! OpenAI 兼容协议适配器（OpenAI / DeepSeek / Moonshot / 本地网关等）。
//!
//! 只依赖 `/chat/completions` 与 `/models` 两个端点；其他协议在后续版本新增适配器。
//! 流式输出走 SSE，非 SSE 响应（部分本地网关忽略 `stream`）会退化成一次性结果。

use std::io::{BufRead, BufReader};
use std::time::Duration;

use serde_json::{json, Value};

use crate::llm::{ChatRequest, ChatResponse, ModelGateway};
use crate::shared::dto::RemoteModelDto;
use crate::shared::error::{AppError, AppResult};

pub struct OpenAiCompatibleGateway {
    base_url: String,
    api_key: String,
    agent: ureq::Agent,
}

impl OpenAiCompatibleGateway {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout(Duration::from_secs(180))
            .build();
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
            agent,
        }
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    fn body(&self, request: &ChatRequest, stream: bool) -> Value {
        let messages: Vec<Value> = request
            .messages
            .iter()
            .map(|m| {
                json!({
                    "role": match m.role {
                        crate::llm::Role::System => "system",
                        crate::llm::Role::User => "user",
                        crate::llm::Role::Assistant => "assistant",
                    },
                    "content": m.content,
                })
            })
            .collect();
        let mut body = json!({
            "model": request.model,
            "temperature": request.temperature,
            "messages": messages,
        });
        if stream {
            body["stream"] = json!(true);
            // 部分供应商（含 OpenAI）需要显式开启才会在流末尾带 usage。
            body["stream_options"] = json!({ "include_usage": true });
        }
        body
    }

    fn send(&self, request: ureq::Request, body: Value) -> AppResult<ureq::Response> {
        // 本地网关（如 Ollama）允许不带 Key。
        let request = if self.api_key.is_empty() {
            request
        } else {
            request.set("Authorization", &format!("Bearer {}", self.api_key))
        };
        match request.send_json(body) {
            Ok(response) => Ok(response),
            Err(ureq::Error::Status(code, response)) => {
                let detail = response.into_string().unwrap_or_default();
                let detail = detail.chars().take(400).collect::<String>();
                Err(map_status(code, &detail))
            }
            Err(ureq::Error::Transport(transport)) => Err(AppError::Network(transport.to_string())),
        }
    }
}

/// HTTP 状态到领域错误的映射：401/403 单独归为 Key 问题，前端需要区分提示。
pub fn map_status(code: u16, detail: &str) -> AppError {
    match code {
        401 | 403 => AppError::InvalidKey(format!("HTTP {code}：{detail}")),
        _ => AppError::Provider(format!("HTTP {code}：{detail}")),
    }
}

impl ModelGateway for OpenAiCompatibleGateway {
    fn chat(&self, request: ChatRequest) -> AppResult<ChatResponse> {
        let body = self.body(&request, false);
        let response = self.send(self.agent.post(&self.endpoint("/chat/completions")), body)?;
        let value: Value = response
            .into_json()
            .map_err(|e| AppError::Provider(format!("响应不是合法 JSON：{e}")))?;
        let content = extract_content(&value)
            .ok_or_else(|| AppError::Provider("响应缺少 choices[0].message.content".to_string()))?;
        let usage = &value["usage"];
        Ok(ChatResponse {
            content,
            prompt_tokens: usage["prompt_tokens"].as_u64().map(|v| v as u32),
            completion_tokens: usage["completion_tokens"].as_u64().map(|v| v as u32),
        })
    }

    fn chat_stream(
        &self,
        request: ChatRequest,
        on_delta: &mut dyn FnMut(&str) -> bool,
    ) -> AppResult<ChatResponse> {
        let body = self.body(&request, true);
        let response = self.send(self.agent.post(&self.endpoint("/chat/completions")), body)?;

        let is_sse = response
            .header("content-type")
            .map(|value| value.contains("event-stream"))
            .unwrap_or(false);
        if !is_sse {
            let value: Value = response
                .into_json()
                .map_err(|e| AppError::Provider(format!("响应不是合法 JSON：{e}")))?;
            let content = extract_content(&value)
                .ok_or_else(|| AppError::Provider("响应缺少正文".to_string()))?;
            on_delta(&content);
            let usage = &value["usage"];
            return Ok(ChatResponse {
                content,
                prompt_tokens: usage["prompt_tokens"].as_u64().map(|v| v as u32),
                completion_tokens: usage["completion_tokens"].as_u64().map(|v| v as u32),
            });
        }

        let mut reader = BufReader::new(response.into_reader());
        let mut line = String::new();
        let mut content = String::new();
        let mut prompt_tokens = None;
        let mut completion_tokens = None;

        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error) => return Err(AppError::Network(format!("读取流失败：{error}"))),
            }
            let Some(data) = line.trim().strip_prefix("data:") else {
                continue;
            };
            match parse_stream_event(data.trim()) {
                StreamEvent::Done => break,
                StreamEvent::Delta(delta) => {
                    content.push_str(&delta);
                    if !on_delta(&delta) {
                        break;
                    }
                }
                StreamEvent::Usage {
                    prompt,
                    completion,
                } => {
                    prompt_tokens = prompt.or(prompt_tokens);
                    completion_tokens = completion.or(completion_tokens);
                }
                StreamEvent::Ignore => {}
            }
        }

        Ok(ChatResponse {
            content,
            prompt_tokens,
            completion_tokens,
        })
    }

    fn list_models(&self) -> AppResult<Vec<RemoteModelDto>> {
        let response = self.send(self.agent.get(&self.endpoint("/models")), Value::Null)?;
        let value: Value = response
            .into_json()
            .map_err(|e| AppError::Provider(format!("响应不是合法 JSON：{e}")))?;
        let data = value["data"]
            .as_array()
            .ok_or_else(|| AppError::Provider("响应缺少 data 数组".to_string()))?;
        Ok(data
            .iter()
            .filter_map(|item| {
                item["id"].as_str().map(|id| RemoteModelDto {
                    id: id.to_string(),
                    owned_by: item["owned_by"].as_str().map(str::to_string),
                })
            })
            .collect())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum StreamEvent {
    Delta(String),
    Usage {
        prompt: Option<u32>,
        completion: Option<u32>,
    },
    Done,
    Ignore,
}

fn parse_stream_event(data: &str) -> StreamEvent {
    if data == "[DONE]" {
        return StreamEvent::Done;
    }
    let Ok(value) = serde_json::from_str::<Value>(data) else {
        return StreamEvent::Ignore;
    };
    if let Some(delta) = value["choices"][0]["delta"]["content"].as_str() {
        if !delta.is_empty() {
            return StreamEvent::Delta(delta.to_string());
        }
    }
    if value["usage"].is_object() {
        return StreamEvent::Usage {
            prompt: value["usage"]["prompt_tokens"].as_u64().map(|v| v as u32),
            completion: value["usage"]["completion_tokens"]
                .as_u64()
                .map(|v| v as u32),
        };
    }
    StreamEvent::Ignore
}

fn extract_content(response: &Value) -> Option<String> {
    let message = &response["choices"][0]["message"]["content"];
    if let Some(text) = message.as_str() {
        return Some(text.to_string());
    }
    // 兼容 content 为 [{type:"text", text:"..."}] 的供应商。
    message.as_array().and_then(|parts| {
        let joined = parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("");
        if joined.is_empty() {
            None
        } else {
            Some(joined)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_delta_and_done() {
        let line = r#"{"choices":[{"delta":{"content":"雪落"}}]}"#;
        assert_eq!(
            parse_stream_event(line),
            StreamEvent::Delta("雪落".to_string())
        );
        assert_eq!(parse_stream_event("[DONE]"), StreamEvent::Done);
        assert_eq!(parse_stream_event(r#"{"choices":[]}"#), StreamEvent::Ignore);
    }

    #[test]
    fn parse_usage_chunk() {
        let line = r#"{"choices":[],"usage":{"prompt_tokens":120,"completion_tokens":30}}"#;
        assert_eq!(
            parse_stream_event(line),
            StreamEvent::Usage {
                prompt: Some(120),
                completion: Some(30)
            }
        );
    }

    #[test]
    fn auth_errors_map_to_invalid_key() {
        assert_eq!(map_status(401, "bad key").code(), "invalid_key");
        assert_eq!(map_status(403, "forbidden").code(), "invalid_key");
        assert_eq!(map_status(500, "boom").code(), "provider");
    }
}
