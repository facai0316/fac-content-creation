//! 事件名与事件载荷。
//!
//! Rust 侧只负责定义名称与结构，实际 emit 由 Tauri 层完成；前端按名称订阅。

use serde::{Deserialize, Serialize};

use crate::shared::dto::ProseRunDto;

pub const BOOK_CREATED: &str = "book://created";
pub const BOOK_UPDATED: &str = "book://updated";
pub const BOOK_DELETED: &str = "book://deleted";
pub const PROVIDER_CHANGED: &str = "provider://changed";
/// 设定集任意变更（增删改/提案确认/提取）。
pub const CODEX_CHANGED: &str = "codex://changed";
/// 生成流式片段：`{ generationId, delta }`。
pub const AI_CHUNK: &str = "ai://chunk";
/// Agent 工具过程事件（react 循环）：`{ generationId, kind, label }`。
pub const AI_STEP: &str = "ai://step";
/// 正文流水线状态变化：携带运行 DTO（入稿时另带整章正文）。
pub const PROSE_UPDATE: &str = "prose://update";
/// 正文流水线出文增量：`{ runId, beat, delta }`。
pub const PROSE_CHUNK: &str = "prose://chunk";
/// 正文流水线瞬时过程事件（思考/补卡产出/收尾叙述流式）：不落库，
/// 前端只展示最新一条，运行状态变化时清掉。
pub const PROSE_STEP: &str = "prose://step";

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

/// 正文卡片载荷：续写/改写工具的产出，前端渲染成卡片等作者确认。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationCard {
    /// `continue` 续写（追加到正文末尾）或 `rewrite` 改写（替换锚点片段）。
    pub kind: String,
    /// 模型给出的正文。
    pub text: String,
    /// 改写锚点：正文里被替换的原文片段；按行/整章定位时为空。
    #[serde(default)]
    pub anchor: Option<String>,
    /// 行号定位替换的起始行（含，从 1 计，口径与 grep_text / 引用块一致）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_line: Option<u64>,
    /// 行号定位替换的结束行（含）；缺省与 start_line 相同。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u64>,
    /// 整章替换：text 为整章新正文，覆盖当前草稿。
    #[serde(default)]
    pub whole_chapter: bool,
}

/// 正文流水线状态变化载荷：前端据此 upsert 运行。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProseUpdate {
    pub run: ProseRunDto,
    /// 仅在刚发生入稿时携带，值是入稿后的整章正文。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter_content: Option<String>,
}

/// 正文流水线出文增量载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProseChunk {
    pub run_id: String,
    pub beat: u64,
    pub delta: String,
}

/// 正文流水线瞬时过程载荷（prose://step）。`kind`：`thinking`（思考流式，
/// detail 是滑动窗口内的思考文本）、`card`（补卡产出流式，detail 是截至
/// 目前的生成文本）、`narration`（编排 Agent 收尾叙述流式）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProseStep {
    pub run_id: String,
    pub kind: String,
    pub label: String,
    /// 累计/滑动窗口文本（kind = thinking / card / narration 时携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// thinking 步骤的活性指示：本轮思考累计字数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_total_chars: Option<u64>,
    /// thinking 步骤的活性指示：本轮思考已耗时（毫秒）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_elapsed_ms: Option<u64>,
}

/// react 循环里的一次思考/工具调用/结果，前端展示为消息内的状态行；
/// `kind = "card"` / `"card_delta"` 时携带卡片载荷（card_delta 为卡片正文
/// 流式预览，text 是截至目前累计的部分正文，前端原地替换）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStep {
    pub generation_id: String,
    /// `thinking`、`tool_call`、`tool_result`、`card` 或 `card_delta`。
    pub kind: String,
    pub label: String,
    /// thinking 步骤的累计思考文本（每次全量下发，前端原地替换）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// 工具结果是否失败（kind = "tool_result" 时有意义）：失败时 label 是错误摘要。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<GenerationCard>,
    /// thinking 步骤的活性指示：本轮思考累计字数（滑动窗口外的全量口径）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_total_chars: Option<u64>,
    /// thinking 步骤的活性指示：本轮思考已耗时（毫秒）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_elapsed_ms: Option<u64>,
}
