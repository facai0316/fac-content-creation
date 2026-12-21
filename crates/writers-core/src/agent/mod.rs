//! agent：生成编排。默认 direct 单次调用；需要多步工具的任务显式走 react loop。

use serde_json::{json, Value};

use crate::llm::{fit_context, ChatMessage, ChatRequest, ModelGateway};
use crate::shared::dto::{AgentMode, ChatTurnDto, GenerationAction};
use crate::shared::error::{AppError, AppResult};

pub trait AgentTool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn call(&self, input: &str) -> AppResult<String>;
}

#[derive(Debug, Clone)]
pub struct AgentTask {
    pub model: String,
    pub temperature: f64,
    pub context_window: i64,
    pub system: Option<String>,
    pub prompt: String,
    pub mode: AgentMode,
}

#[derive(Debug, Clone)]
pub struct AgentOutcome {
    pub content: String,
    pub steps: usize,
    pub mode: AgentMode,
}

pub struct AgentService<G: ModelGateway> {
    gateway: G,
    tools: Vec<Box<dyn AgentTool>>,
    max_steps: usize,
}

const DEFAULT_SYSTEM: &str =
    "你是一位中文小说写作助手。回答直接给可用的正文或改写结果，不要解释你的流程。";

impl<G: ModelGateway> AgentService<G> {
    pub fn new(gateway: G) -> Self {
        Self {
            gateway,
            tools: Vec::new(),
            max_steps: 4,
        }
    }

    pub fn with_tools(mut self, tools: Vec<Box<dyn AgentTool>>) -> Self {
        self.tools = tools;
        self
    }

    pub fn with_max_steps(mut self, max_steps: usize) -> Self {
        self.max_steps = max_steps.max(1);
        self
    }

    pub fn run(&self, task: AgentTask) -> AppResult<AgentOutcome> {
        match task.mode {
            AgentMode::Direct => self.run_direct(task),
            AgentMode::React => self.run_react(task),
        }
    }

    fn run_direct(&self, task: AgentTask) -> AppResult<AgentOutcome> {
        let messages = vec![
            ChatMessage::system(task.system.unwrap_or_else(|| DEFAULT_SYSTEM.to_string())),
            ChatMessage::user(task.prompt),
        ];
        let response = self.gateway.chat(ChatRequest {
            model: task.model,
            temperature: task.temperature,
            messages: fit_context(messages, task.context_window),
        })?;
        Ok(AgentOutcome {
            content: response.content,
            steps: 1,
            mode: AgentMode::Direct,
        })
    }

    fn run_react(&self, task: AgentTask) -> AppResult<AgentOutcome> {
        if self.tools.is_empty() {
            return Err(AppError::Validation(
                "react 模式需要至少注册一个工具".to_string(),
            ));
        }
        let mut messages = vec![
            ChatMessage::system(self.react_system(task.system.as_deref())),
            ChatMessage::user(task.prompt),
        ];
        let mut last_content = String::new();

        for step in 1..=self.max_steps {
            let response = self.gateway.chat(ChatRequest {
                model: task.model.clone(),
                temperature: task.temperature,
                messages: fit_context(messages.clone(), task.context_window),
            })?;
            last_content = response.content.clone();

            match parse_decision(&response.content) {
                Decision::Final(text) => {
                    return Ok(AgentOutcome {
                        content: text,
                        steps: step,
                        mode: AgentMode::React,
                    })
                }
                Decision::Tool { name, input } => {
                    let tool = self
                        .tools
                        .iter()
                        .find(|t| t.name() == name)
                        .ok_or_else(|| AppError::Validation(format!("未注册的工具：{name}")))?;
                    let observation = tool.call(&input)?;
                    messages.push(ChatMessage::assistant(response.content));
                    messages.push(ChatMessage::user(format!(
                        "工具 {name} 返回：\n{observation}\n请据此继续；若信息足够，返回 {{\"final\":\"最终内容\"}}。"
                    )));
                }
            }
        }

        // 步数用尽：把最后一轮内容当作答案返回，交由上层决定是否重试。
        Ok(AgentOutcome {
            content: last_content,
            steps: self.max_steps,
            mode: AgentMode::React,
        })
    }

    fn react_system(&self, system: Option<&str>) -> String {
        let tools = self
            .tools
            .iter()
            .map(|t| format!("- {}：{}", t.name(), t.description()))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "{}\n\n你可以使用以下工具：\n{tools}\n\n\
             每轮只输出一个 JSON 对象：需要工具时输出 {{\"tool\":\"工具名\",\"input\":\"参数\"}}；\
             可以直接回答时输出 {{\"final\":\"最终内容\"}}。不要输出 JSON 之外的文字。",
            system.unwrap_or(DEFAULT_SYSTEM)
        )
    }
}

enum Decision {
    Final(String),
    Tool { name: String, input: String },
}

/// 宽容解析：模型若直接给了自然语言答案，就当作 final。
fn parse_decision(content: &str) -> Decision {
    let trimmed = content.trim();
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if end > start {
            if let Ok(value) = serde_json::from_str::<Value>(&trimmed[start..=end]) {
                if let Some(final_text) = value["final"].as_str() {
                    return Decision::Final(final_text.to_string());
                }
                if let Some(name) = value["tool"].as_str() {
                    let input = match &value["input"] {
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    };
                    return Decision::Tool {
                        name: name.to_string(),
                        input,
                    };
                }
            }
        }
    }
    Decision::Final(trimmed.to_string())
}

/// 调试用：把工具信息整理成 JSON，便于上层展示。
pub fn describe_tools(tools: &[Box<dyn AgentTool>]) -> Value {
    json!(tools
        .iter()
        .map(|t| json!({"name": t.name(), "description": t.description()}))
        .collect::<Vec<_>>())
}

// ---------- 右栏生成：上下文装配 ----------

/// 喂给模型的本章上下文。大纲/设定集尚未建表，先用书名、作品简介与章节标题代替。
#[derive(Debug, Clone)]
pub struct ChapterContext {
    pub book_title: String,
    pub synopsis: Option<String>,
    pub chapter_title: String,
    pub chapter_index: i64,
    pub word_count: i64,
    pub chapter_content: String,
}

/// 正文尾部预算：够模型接上语气，又不至于把上下文窗口吃满。
pub const TAIL_CHARS: usize = 2_000;

const GENERATION_SYSTEM: &str = "你是中文小说写作助手，与作者共同创作。\
只输出可以直接使用的正文或明确的问题清单；不要寒暄，不要复述任务，不要解释你的思路。\
保持既定人称、语气与节奏，不擅自引入新设定。";

/// 取正文尾部：按字符截断，尽量从段落开头开始，避免半句话。
pub fn tail_slice(text: &str, max_chars: usize) -> &str {
    let total = text.chars().count();
    if total <= max_chars {
        return text;
    }
    let skip = total - max_chars;
    let byte_start = text
        .char_indices()
        .nth(skip)
        .map(|(index, _)| index)
        .unwrap_or(0);
    let tail = &text[byte_start..];
    // 在前 300 字内找最近的换行，让续写从自然段开始。
    match tail.char_indices().take(300).find(|(_, ch)| *ch == '\n') {
        Some((index, ch)) => &tail[index + ch.len_utf8()..],
        None => tail,
    }
}

fn task_instruction(action: GenerationAction, prompt: &str) -> String {
    match action {
        GenerationAction::Continue => {
            let hint = if prompt.trim().is_empty() {
                String::new()
            } else {
                format!("\n作者补充要求：{prompt}")
            };
            format!("从正文末尾自然续写约 300 字，衔接情节与语气。只输出续写正文。{hint}")
        }
        GenerationAction::Consistency => {
            let hint = if prompt.trim().is_empty() {
                String::new()
            } else {
                format!("\n作者补充要求：{prompt}")
            };
            format!(
                "检查「正文最近内容」与设定摘要、章节标题之间是否存在矛盾（人物、时间线、物品、称呼）。\
逐条列出问题与依据；没有发现矛盾就直接说明。{hint}"
            )
        }
        GenerationAction::Polish => {
            let hint = if prompt.trim().is_empty() {
                String::new()
            } else {
                format!("\n作者补充要求：{prompt}")
            };
            format!("润色「待润色片段」，保持情节、人称与信息量不变。只输出润色后的文字。{hint}")
        }
        GenerationAction::Chat => {
            if prompt.trim().is_empty() {
                "结合当前章节，给作者下一步写作建议。".to_string()
            } else {
                prompt.to_string()
            }
        }
    }
}

/// 装配一次生成的消息列表：system + 历史 + 带上下文的 user。
pub fn build_generation_messages(
    context: &ChapterContext,
    action: GenerationAction,
    prompt: &str,
    selection: Option<&str>,
    history: &[ChatTurnDto],
) -> Vec<ChatMessage> {
    let tail = tail_slice(&context.chapter_content, TAIL_CHARS);
    let tail = if tail.trim().is_empty() {
        "（本章还没有正文）"
    } else {
        tail
    };
    let synopsis = context
        .synopsis
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("（未填写，按正文推断）");

    let mut user = format!(
        "【作品】《{title}》\n\
         【设定摘要】{synopsis}\n\
         【当前章节】第 {index} 章 {chapter} · 已写 {words} 字\n\
         【正文最近内容】\n{tail}\n",
        title = context.book_title,
        index = context.chapter_index,
        chapter = context.chapter_title,
        words = context.word_count,
    );

    if action == GenerationAction::Polish {
        let target = selection
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or(tail);
        user.push_str(&format!("【待润色片段】\n{target}\n"));
    }

    user.push_str(&format!(
        "【任务】\n{}",
        task_instruction(action, prompt)
    ));

    let mut messages = vec![ChatMessage::system(GENERATION_SYSTEM)];
    for turn in history.iter().rev().take(6).rev() {
        let content = turn.content.trim();
        if content.is_empty() {
            continue;
        }
        if turn.role == "assistant" {
            messages.push(ChatMessage::assistant(content));
        } else {
            messages.push(ChatMessage::user(content));
        }
    }
    messages.push(ChatMessage::user(user));
    messages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::dto::GenerationAction;

    fn context(content: &str) -> ChapterContext {
        ChapterContext {
            book_title: "长夜将明".to_string(),
            synopsis: Some("民国背景，主角沈砚追查一枚青铜钥匙。".to_string()),
            chapter_title: "雪夜来客".to_string(),
            chapter_index: 2,
            word_count: 1_200,
            chapter_content: content.to_string(),
        }
    }

    #[test]
    fn tail_keeps_recent_text_and_skips_partial_line() {
        let text = format!("开头标记\n{}\n最后一句。", "中间".repeat(1_500));
        let tail = tail_slice(&text, TAIL_CHARS);
        assert!(tail.chars().count() <= TAIL_CHARS);
        assert!(!tail.contains("开头标记"));
        assert!(tail.ends_with("最后一句。"));
    }

    #[test]
    fn prompt_contains_book_chapter_and_task() {
        let messages = build_generation_messages(
            &context("沈砚推门进来。"),
            GenerationAction::Continue,
            "",
            None,
            &[],
        );
        let user = &messages.last().expect("user").content;
        assert!(user.contains("《长夜将明》"));
        assert!(user.contains("第 2 章 雪夜来客"));
        assert!(user.contains("沈砚推门进来。"));
        assert!(user.contains("续写约 300 字"));
        assert!(!user.contains("待润色片段"));
    }

    #[test]
    fn polish_includes_selection_and_history_order() {
        let messages = build_generation_messages(
            &context("原文。"),
            GenerationAction::Polish,
            "",
            Some("他把钥匙按进掌心。"),
            &[
                ChatTurnDto {
                    role: "user".to_string(),
                    content: "先问一句".to_string(),
                },
                ChatTurnDto {
                    role: "assistant".to_string(),
                    content: "上一轮回答".to_string(),
                },
            ],
        );
        assert_eq!(messages.len(), 4);
        assert!(matches!(messages[1].role, crate::llm::Role::User));
        assert!(matches!(messages[2].role, crate::llm::Role::Assistant));
        let user = &messages.last().expect("user").content;
        assert!(user.contains("【待润色片段】"));
        assert!(user.contains("按进掌心"));
        assert!(user.contains("只输出润色后的文字"));
    }
}
