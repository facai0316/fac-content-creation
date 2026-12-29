//! 博查（bochaai.com）联网搜索工具。
//!
//! API Key 存 `secret` 表（account 固定 `bocha`），加密方案与模型 provider 的
//! key 完全一致。Key 未配置时 `bocha_search_tool` 返回 None，工具不装配，
//! 对 agent 完全不可见。

use std::time::Duration;

use serde_json::{json, Value};

use crate::agent::AgentTool;
use crate::llm::secrets::SecretStore;
use crate::shared::error::{AppError, AppResult};

/// 博查 API key 在 secret 表里的 account。
pub const BOCHA_SECRET_ACCOUNT: &str = "bocha";

const BOCHA_SEARCH_URL: &str = "https://api.bochaai.com/v1/web-search";
/// 单次返回的结果条数上限，防撑爆上下文窗口。
const MAX_RESULTS: usize = 10;
/// 单条摘要的字符上限。
const SUMMARY_MAX_CHARS: usize = 400;
/// 工具输出的总字符上限。
const OUTPUT_MAX_CHARS: usize = 4_000;
const HTTP_TIMEOUT_SECS: u64 = 30;

/// 读取博查 key；未配置或为空白返回 None。
pub fn bocha_api_key(secrets: &dyn SecretStore) -> Option<String> {
    secrets
        .get(BOCHA_SECRET_ACCOUNT)
        .ok()
        .and_then(|key| key)
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
}

/// 装配入口：key 存在才返回工具实例，未配置则工具不出现。
pub fn bocha_search_tool(secrets: &dyn SecretStore) -> Option<WebSearchTool> {
    bocha_api_key(secrets).map(WebSearchTool::new)
}

/// 设置页展示用：是否已配置 key。
pub fn has_api_key(secrets: &dyn SecretStore) -> bool {
    bocha_api_key(secrets).is_some()
}

pub struct WebSearchTool {
    api_key: String,
}

impl WebSearchTool {
    pub fn new(api_key: String) -> Self {
        Self { api_key }
    }

    fn search(&self, query: &str, count: usize) -> AppResult<String> {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .build();
        let resp = agent
            .post(BOCHA_SEARCH_URL)
            .set("Authorization", &format!("Bearer {}", self.api_key))
            .send_json(json!({"query": query, "count": count, "summary": true}))
            .map_err(|err| match err {
                ureq::Error::Status(code, resp) => {
                    let body = resp.into_string().unwrap_or_default();
                    let detail = body.chars().take(300).collect::<String>();
                    AppError::Internal(format!("博查搜索 HTTP {code}: {detail}"))
                }
                other => AppError::Internal(format!("博查搜索请求失败: {other}")),
            })?;
        let value: Value = resp
            .into_json()
            .map_err(|err| AppError::Internal(format!("博查搜索响应解析失败: {err}")))?;
        Ok(Self::format_results(&value))
    }

    /// 把博查响应压成模型可读的条目列表，套用输出长度防护。
    fn format_results(value: &Value) -> String {
        let pages = value
            .pointer("/data/webPages/value")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if pages.is_empty() {
            return "没有搜索到相关内容，可换个关键词重试。".to_string();
        }
        let mut out = String::new();
        let mut truncated = false;
        for (idx, page) in pages.iter().take(MAX_RESULTS).enumerate() {
            let title = page.get("name").and_then(Value::as_str).unwrap_or("");
            let site = page.get("siteName").and_then(Value::as_str).unwrap_or("");
            let url = page.get("url").and_then(Value::as_str).unwrap_or("");
            let summary = page
                .get("summary")
                .and_then(Value::as_str)
                .or_else(|| page.get("snippet").and_then(Value::as_str))
                .unwrap_or("");
            let summary: String = summary.chars().take(SUMMARY_MAX_CHARS).collect();
            let entry = format!(
                "{}. 【{title}】{site}\n{summary}\n{url}\n\n",
                idx + 1
            );
            if out.chars().count() + entry.chars().count() > OUTPUT_MAX_CHARS {
                truncated = true;
                break;
            }
            out.push_str(&entry);
        }
        if truncated {
            out.push_str("（结果过长已截断，可用更具体的关键词缩小范围）\n");
        }
        out
    }
}

impl AgentTool for WebSearchTool {
    fn name(&self) -> &str {
        "web_search"
    }

    fn description(&self) -> &str {
        "联网搜索（博查引擎）：需要实时信息、现实世界的素材、事件、人物或术语背景，\
或对生成内容的事实性拿不准时调用。返回网页标题、站点、内容摘要与链接。\
设定集与正文内容不要用本工具查，用对应的设定集/正文检索工具。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "搜索关键词，建议不超过 70 字，可用空格分隔多个词"},
                "count": {"type": "integer", "description": "返回结果条数，默认 8，最大 10"}
            },
            "required": ["query"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = serde_json::from_str::<Value>(input.trim())
            .map_err(|_| AppError::Validation("工具入参需要是 JSON 对象".to_string()))?;
        let query = value
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| AppError::Validation("缺少 query".to_string()))?;
        let count = value
            .get("count")
            .and_then(Value::as_u64)
            .unwrap_or(8)
            .clamp(1, MAX_RESULTS as u64) as usize;
        self.search(query, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_results_get_hint() {
        let value = json!({"code": 200, "data": {"webPages": {"value": []}}});
        assert_eq!(WebSearchTool::format_results(&value), "没有搜索到相关内容，可换个关键词重试。");
    }

    #[test]
    fn formats_entries_with_caps() {
        let pages: Vec<Value> = (0..20)
            .map(|i| {
                json!({
                    "name": format!("标题{i}"),
                    "siteName": "站点",
                    "url": format!("https://example.com/{i}"),
                    "summary": "摘要内容",
                })
            })
            .collect();
        let value = json!({"data": {"webPages": {"value": pages}}});
        let out = WebSearchTool::format_results(&value);
        // 条数截断到 MAX_RESULTS
        assert!(out.contains("10. 【标题9】"));
        assert!(!out.contains("11. 【标题10】"));
    }

    #[test]
    fn long_summary_truncated_per_item() {
        let value = json!({"data": {"webPages": {"value": [{
            "name": "标题", "siteName": "站点", "url": "https://example.com",
            "summary": "长".repeat(1_000),
        }]}}});
        let out = WebSearchTool::format_results(&value);
        assert!(out.chars().count() < 800);
    }

    #[test]
    fn missing_query_rejected() {
        let tool = WebSearchTool::new("k".to_string());
        assert!(tool.call("{}").is_err());
        assert!(tool.call(r#"{"query": "  "}"#).is_err());
        assert!(tool.call("not-json").is_err());
    }
}
