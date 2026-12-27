//! 梗概选项的解析与类型（ADR 0007 定义结构；ADR 0008 后梗概由编排 Agent
//! 通过 offer_outlines 工具直接给出，不再单独调模型生成/自选）。

use serde::{Deserialize, Serialize};

use crate::shared::error::{AppError, AppResult};

/// 梗概选项（offPlan = 违反禁令或背离节拍目标）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineOption {
    pub id: String,
    pub summary: String,
    #[serde(default)]
    pub off_plan: bool,
}

/// 宽容解析：截取首尾大括号内的 JSON 对象（与 build_chapter_plan_from_output 一致）。
pub(crate) fn extract_json(output: &str) -> AppResult<serde_json::Value> {
    let trimmed = output.trim();
    let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) else {
        return Err(AppError::Internal("模型输出不是 JSON 对象".to_string()));
    };
    serde_json::from_str(&trimmed[start..=end])
        .map_err(|error| AppError::Internal(format!("模型输出解析失败：{error}")))
}
