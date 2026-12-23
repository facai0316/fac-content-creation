//! agent：生成编排。默认 direct 单次调用；需要多步工具的任务显式走 react loop。

use serde_json::{json, Value};

use crate::llm::{fit_context, ChatMessage, ChatRequest, ModelGateway, ToolDef};
use crate::shared::dto::{AgentMode, ChatTurnDto, GenerationAction};
use crate::shared::error::{AppError, AppResult};

pub trait AgentTool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    /// 工具入参的 JSON Schema（原生 function calling 通道）。
    fn parameters(&self) -> Value {
        json!({"type": "object", "properties": {}})
    }
    /// 执行工具：`input` 是模型传入的 JSON 参数字符串。
    fn call(&self, input: &str) -> AppResult<String>;
}

#[derive(Debug, Clone)]
pub struct AgentTask {
    pub model: String,
    pub temperature: f64,
    pub context_window: i64,
    pub system: Option<String>,
    pub prompt: String,
    /// 追加在 system 与最终 user 消息之间的历史轮次（讨论上下文）。
    pub history: Vec<ChatMessage>,
    pub mode: AgentMode,
}

#[derive(Debug, Clone)]
pub struct AgentOutcome {
    pub content: String,
    pub steps: usize,
    pub mode: AgentMode,
    /// true = 工具轮次耗尽被截断（每轮都有工具调用直到 max_steps 用完），
    /// 前端据此展示「轮次耗尽」提示并允许继续。
    pub exhausted: bool,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
}

/// 流式 react 循环的事件：`Thinking` 是推理模型的思考增量（独立于正文），
/// `Content` 是正文增量（原生通道，与工具调用天然分离）。
pub enum AgentStreamEvent<'a> {
    Thinking(&'a str),
    ToolCall { name: &'a str, input: &'a str },
    ToolResult { name: &'a str, summary: &'a str, is_error: bool },
    Content(&'a str),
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
        let mut messages = vec![ChatMessage::system(
            task.system.unwrap_or_else(|| DEFAULT_SYSTEM.to_string()),
        )];
        messages.extend(task.history);
        messages.push(ChatMessage::user(task.prompt));
        let response = self.gateway.chat(ChatRequest {
            model: task.model,
            temperature: task.temperature,
            messages: fit_context(messages, task.context_window),
            tools: Vec::new(),
        })?;
        Ok(AgentOutcome {
            content: response.content,
            steps: 1,
            mode: AgentMode::Direct,
            exhausted: false,
            prompt_tokens: response.prompt_tokens.unwrap_or(0),
            completion_tokens: response.completion_tokens.unwrap_or(0),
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
        ];
        messages.extend(task.history);
        messages.push(ChatMessage::user(task.prompt));
        let mut last_content = String::new();
        let mut prompt_tokens = 0u32;
        let mut completion_tokens = 0u32;

        for step in 1..=self.max_steps {
            let response = self.gateway.chat(ChatRequest {
                model: task.model.clone(),
                temperature: task.temperature,
                messages: fit_context(messages.clone(), task.context_window),
                tools: self.tool_defs(),
            })?;
            prompt_tokens += response.prompt_tokens.unwrap_or(0);
            completion_tokens += response.completion_tokens.unwrap_or(0);
            last_content = response.content.clone();

            // 原生工具通道没有调用：本轮就是最终回答。
            if response.tool_calls.is_empty() {
                return Ok(AgentOutcome {
                    content: last_content,
                    steps: step,
                    mode: AgentMode::React,
                    exhausted: false,
                    prompt_tokens,
                    completion_tokens,
                });
            }
            // 逐个执行工具调用，结果以 Tool 消息按调用 id 回传。
            // 单个工具失败不终止整轮：把失败原因当结果回灌，让模型修正重试。
            let mut tool_messages = Vec::new();
            for call in &response.tool_calls {
                let input = call.arguments.to_string();
                let observation = match self.tools.iter().find(|t| t.name() == call.name) {
                    None => {
                        eprintln!("[agent] 工具调用失败：未注册的工具 {}", call.name);
                        format!(
                            "未注册的工具：{}。请对照系统提示里的可用工具重试。",
                            call.name
                        )
                    }
                    Some(tool) => tool.call(&input).unwrap_or_else(|error| {
                        eprintln!("[agent] 工具 {} 执行失败：{error}", call.name);
                        format!("工具执行失败：{error}。请修正入参后重试。")
                    }),
                };
                tool_messages.push(ChatMessage::tool_response(call.id.clone(), observation));
            }
            messages.push(ChatMessage::assistant_with_tool_calls(
                response.content.clone(),
                response.tool_calls.clone(),
            ));
            messages.extend(tool_messages);
            messages.push(ChatMessage::user(
                "工具结果如上。请据此继续；信息足够时直接给出最终回答。".to_string(),
            ));
        }

        // 步数用尽：把最后一轮内容当作答案返回，交由上层决定是否重试。
        Ok(AgentOutcome {
            content: last_content,
            steps: self.max_steps,
            mode: AgentMode::React,
            exhausted: true,
            prompt_tokens,
            completion_tokens,
        })
    }

    /// 流式 react 循环：正文增量经原生通道直接以 `Content` 事件流出，
    /// 推理增量走 `Thinking`；工具调用从 `ChatResponse.tool_calls`（独立
    /// 于正文的通道）取出，以 `ToolCall`/`ToolResult` 事件通知。`is_cancelled`
    /// 返回 true 时在最近的增量处停下，保留已流出内容。
    pub fn run_stream(
        &self,
        task: AgentTask,
        is_cancelled: &dyn Fn() -> bool,
        on_event: &mut dyn FnMut(AgentStreamEvent<'_>),
    ) -> AppResult<AgentOutcome> {
        if self.tools.is_empty() {
            return Err(AppError::Validation(
                "react 模式需要至少注册一个工具".to_string(),
            ));
        }
        let mut messages = vec![
            ChatMessage::system(self.react_system(task.system.as_deref())),
        ];
        messages.extend(task.history);
        messages.push(ChatMessage::user(task.prompt));
        let mut last_content = String::new();
        let mut prompt_tokens = 0u32;
        let mut completion_tokens = 0u32;

        for step in 1..=self.max_steps {
            // 两个回调都要触发 on_event，用 RefCell 共享可变借用。
            let sink = std::cell::RefCell::new(&mut *on_event);
            let response = self.gateway.chat_stream(
                ChatRequest {
                    model: task.model.clone(),
                    temperature: task.temperature,
                    messages: fit_context(messages.clone(), task.context_window),
                    tools: self.tool_defs(),
                },
                &mut |delta| {
                    if is_cancelled() {
                        return false;
                    }
                    sink.borrow_mut()(AgentStreamEvent::Content(delta));
                    true
                },
                &mut |reasoning| {
                    sink.borrow_mut()(AgentStreamEvent::Thinking(reasoning));
                },
            )?;
            prompt_tokens += response.prompt_tokens.unwrap_or(0);
            completion_tokens += response.completion_tokens.unwrap_or(0);
            last_content = response.content.clone();

            // 中断：保留已流出的正文（可能为空）。
            if is_cancelled() {
                return Ok(AgentOutcome {
                    content: last_content,
                    steps: step,
                    mode: AgentMode::React,
                    exhausted: false,
                    prompt_tokens,
                    completion_tokens,
                });
            }

            // 原生工具通道没有调用：本轮就是最终回答。
            if response.tool_calls.is_empty() {
                return Ok(AgentOutcome {
                    content: last_content,
                    steps: step,
                    mode: AgentMode::React,
                    exhausted: false,
                    prompt_tokens,
                    completion_tokens,
                });
            }

            // 逐个执行工具调用并外发事件，结果以 Tool 消息按调用 id 回传。
            // 单个工具失败不终止整轮：把失败原因当结果回灌，让模型修正重试。
            let mut tool_messages = Vec::new();
            for call in &response.tool_calls {
                let input = call.arguments.to_string();
                on_event(AgentStreamEvent::ToolCall {
                    name: &call.name,
                    input: &input,
                });
                let (observation, is_error) = match self.tools.iter().find(|t| t.name() == call.name) {
                    None => {
                        eprintln!("[agent] 工具调用失败：未注册的工具 {}", call.name);
                        (
                            format!(
                                "未注册的工具：{}。请对照系统提示里的可用工具重试。",
                                call.name
                            ),
                            true,
                        )
                    }
                    Some(tool) => match tool.call(&input) {
                        Ok(output) => (output, false),
                        Err(error) => {
                            eprintln!("[agent] 工具 {} 执行失败：{error}", call.name);
                            (
                                format!("工具执行失败：{error}。请修正入参后重试。"),
                                true,
                            )
                        }
                    },
                };
                let summary = clip_chars(&observation, TOOL_RESULT_SUMMARY_CHARS);
                on_event(AgentStreamEvent::ToolResult {
                    name: &call.name,
                    summary: &summary,
                    is_error,
                });
                tool_messages.push(ChatMessage::tool_response(call.id.clone(), observation));
            }
            messages.push(ChatMessage::assistant_with_tool_calls(
                response.content.clone(),
                response.tool_calls.clone(),
            ));
            messages.extend(tool_messages);
            messages.push(ChatMessage::user(
                "工具结果如上。请据此继续；信息足够时直接给出最终回答。".to_string(),
            ));
        }

        // 步数用尽：把最后一轮内容当作答案返回，交由上层决定是否重试。
        Ok(AgentOutcome {
            content: last_content,
            steps: self.max_steps,
            mode: AgentMode::React,
            exhausted: true,
            prompt_tokens,
            completion_tokens,
        })
    }

    /// 注册给模型的工具定义（原生 function calling 通道）。
    fn tool_defs(&self) -> Vec<ToolDef> {
        self.tools
            .iter()
            .map(|tool| ToolDef {
                name: tool.name().to_string(),
                description: tool.description().to_string(),
                parameters: tool.parameters(),
            })
            .collect()
    }

    fn react_system(&self, system: Option<&str>) -> String {
        let tools = self
            .tools
            .iter()
            .map(|t| format!("- {}：{}", t.name(), t.description()))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "{}\n\n可用工具：\n{tools}\n\n\
             需要查资料或提交数据时调用对应工具；信息足够时直接给出最终回答。",
            system.unwrap_or(DEFAULT_SYSTEM)
        )
    }
}

/// 工具结果在 `ToolResult` 事件里的摘要长度上限。
const TOOL_RESULT_SUMMARY_CHARS: usize = 200;

pub fn clip_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let cut: String = text.chars().take(max_chars).collect();
    format!("{cut}…")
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
    /// 设定集注入块：常驻层 + 召回层装配好的文本，由 commands 层产出。
    pub codex_block: String,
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
        GenerationAction::Setup => {
            let hint = if prompt.trim().is_empty() {
                String::new()
            } else {
                format!("\n作者提供的世界观描述：\n{prompt}")
            };
            format!(
                "请把上面的世界观描述整理成结构化设定集：先用 search_codex 了解已有设定避免重复，\
再通过 propose_codex 逐条提交提案——实体（角色/势力/地点/物品/生物/概念）、实体间关系、\
重要历程事件与关键条目，每条提案给出一句话依据；一批尽量完整，不要遗漏主要人物与势力。\
全部提交后，用一两句话总结提出的提案数量与要点。{hint}"
            )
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
         【设定摘要】{synopsis}\n",
        title = context.book_title,
    );

    let codex = context.codex_block.trim();
    if !codex.is_empty() {
        user.push_str(&format!("【设定参考】\n{codex}\n"));
    }

    user.push_str(&format!(
        "【当前章节】第 {index} 章 {chapter} · 已写 {words} 字\n\
         【正文最近内容】\n{tail}\n",
        index = context.chapter_index,
        chapter = context.chapter_title,
        words = context.word_count,
    ));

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
    use crate::llm::{ChatRequest, ChatResponse, ModelGateway, ToolCallOut};
    use crate::shared::dto::GenerationAction;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    // ---------- run_stream（原生工具通道） ----------

    /// 按预设轮次流式返回的网关：正文增量、推理增量与原生工具调用各自独立。
    #[derive(Clone)]
    struct StreamMockGateway {
        rounds: Arc<Mutex<VecDeque<MockRound>>>,
    }

    struct MockRound {
        deltas: Vec<String>,
        reasoning: Vec<String>,
        tool_calls: Vec<ToolCallOut>,
    }

    impl StreamMockGateway {
        fn new(rounds: Vec<MockRound>) -> Self {
            Self {
                rounds: Arc::new(Mutex::new(rounds.into_iter().collect())),
            }
        }

        fn text_round(deltas: Vec<&str>) -> MockRound {
            MockRound {
                deltas: deltas.into_iter().map(str::to_string).collect(),
                reasoning: Vec::new(),
                tool_calls: Vec::new(),
            }
        }
    }

    impl ModelGateway for StreamMockGateway {
        fn chat(&self, _request: ChatRequest) -> AppResult<ChatResponse> {
            panic!("run_stream 不应走非流式路径");
        }

        fn chat_stream(
            &self,
            _request: ChatRequest,
            on_delta: &mut dyn FnMut(&str) -> bool,
            on_reasoning: &mut dyn FnMut(&str),
        ) -> AppResult<ChatResponse> {
            let round = self
                .rounds
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(MockRound {
                    deltas: Vec::new(),
                    reasoning: Vec::new(),
                    tool_calls: Vec::new(),
                });
            for delta in &round.reasoning {
                on_reasoning(delta);
            }
            let mut content = String::new();
            for delta in &round.deltas {
                if !on_delta(delta) {
                    return Ok(ChatResponse {
                        content,
                        tool_calls: Vec::new(),
                        prompt_tokens: Some(10),
                        completion_tokens: Some(5),
                    });
                }
                content.push_str(delta);
            }
            Ok(ChatResponse {
                content,
                tool_calls: round.tool_calls,
                prompt_tokens: Some(10),
                completion_tokens: Some(5),
            })
        }

        fn list_models(&self) -> AppResult<Vec<crate::shared::dto::RemoteModelDto>> {
            Ok(vec![])
        }
    }

    struct EchoTool;

    impl AgentTool for EchoTool {
        fn name(&self) -> &str {
            "echo"
        }

        fn description(&self) -> &str {
            "原样返回输入"
        }

        fn call(&self, input: &str) -> AppResult<String> {
            Ok(format!("回声：{input}"))
        }
    }

    fn stream_task() -> AgentTask {
        AgentTask {
            model: "mock".to_string(),
            temperature: 0.7,
            context_window: 8_000,
            system: None,
            prompt: "写一句开头".to_string(),
            history: Vec::new(),
            mode: AgentMode::React,
        }
    }

    fn no_cancel() -> impl Fn() -> bool {
        || false
    }

    #[test]
    fn run_stream_emits_reasoning_tool_events_then_content() {
        // 第一轮：推理增量 + 原生工具调用（与正文分离）；第二轮：纯正文增量。
        let gateway = StreamMockGateway::new(vec![
            MockRound {
                deltas: vec![],
                reasoning: vec!["用户想写开头，先取设定。".to_string()],
                tool_calls: vec![ToolCallOut {
                    id: "call-1".to_string(),
                    name: "echo".to_string(),
                    arguments: serde_json::json!({"query": "雨夜"}),
                }],
            },
            StreamMockGateway::text_round(vec!["雨夜里，", "他推开了门。"]),
        ]);
        let service = AgentService::new(gateway).with_tools(vec![Box::new(EchoTool)]);

        let events: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let outcome = service
            .run_stream(stream_task(), &no_cancel(), &mut |event| {
                let mut log = sink.lock().unwrap();
                match event {
                    AgentStreamEvent::Thinking(delta) => {
                        log.push(("thinking".into(), delta.to_string()))
                    }
                    AgentStreamEvent::Content(delta) => {
                        log.push(("content".into(), delta.to_string()))
                    }
                    AgentStreamEvent::ToolCall { name, input } => {
                        log.push(("call".into(), format!("{name}:{input}")))
                    }
                    AgentStreamEvent::ToolResult { name, summary, .. } => {
                        log.push(("result".into(), format!("{name}:{summary}")))
                    }
                }
            })
            .expect("流式 react 完成");

        assert_eq!(outcome.content, "雨夜里，他推开了门。");
        assert_eq!(outcome.steps, 2);
        assert_eq!(outcome.prompt_tokens, 20);
        assert_eq!(outcome.completion_tokens, 10);

        let log = events.lock().unwrap();
        let kinds: Vec<&str> = log.iter().map(|(kind, _)| kind.as_str()).collect();
        assert_eq!(
            kinds,
            vec!["thinking", "call", "result", "content", "content"]
        );
        // 工具入参是结构化参数的 JSON 序列化；正文增量原样透传。
        assert!(log.iter().any(|(_, d)| d == "echo:{\"query\":\"雨夜\"}"));
        assert!(log
            .iter()
            .any(|(_, d)| d == "echo:回声：{\"query\":\"雨夜\"}"));
        assert!(log.iter().any(|(kind, d)| kind == "content" && d == "雨夜里，"));
    }

    #[test]
    fn run_stream_plain_text_reply_streams_directly() {
        // 模型直接给自然语言：增量原样透传为 Content，无任何解析损耗。
        let gateway = StreamMockGateway::new(vec![StreamMockGateway::text_round(vec![
            "雨夜里，",
            "他推开了门。",
        ])]);
        let service = AgentService::new(gateway).with_tools(vec![Box::new(EchoTool)]);
        let mut contents = Vec::new();
        let outcome = service
            .run_stream(stream_task(), &no_cancel(), &mut |event| {
                if let AgentStreamEvent::Content(delta) = event {
                    contents.push(delta.to_string());
                }
            })
            .expect("直接回答应生效");
        assert_eq!(outcome.content, "雨夜里，他推开了门。");
        assert_eq!(contents, vec!["雨夜里，", "他推开了门。"]);
    }

    #[test]
    fn run_stream_stops_on_cancel_and_keeps_partial_content() {
        // 第一轮就请求取消：网关在首个增量处停下，正文为空但不报错。
        let gateway = StreamMockGateway::new(vec![StreamMockGateway::text_round(vec![
            "未完",
            "成",
        ])]);
        let service = AgentService::new(gateway).with_tools(vec![Box::new(EchoTool)]);
        let cancelled = AtomicBoolLike::new();
        let outcome = service
            .run_stream(stream_task(), &|| cancelled.is_set(), &mut |_| {})
            .expect("取消不是错误");
        assert_eq!(outcome.content, "");
        assert_eq!(outcome.steps, 1);
    }

    /// 测试用的取消标记，语义同 std 的 AtomicBool。
    struct AtomicBoolLike(std::sync::atomic::AtomicBool);

    impl AtomicBoolLike {
        fn new() -> Self {
            Self(std::sync::atomic::AtomicBool::new(true))
        }
        fn is_set(&self) -> bool {
            self.0.load(std::sync::atomic::Ordering::Relaxed)
        }
    }

    #[test]
    fn setup_action_instruction_requests_propose_calls() {
        let instruction = task_instruction(GenerationAction::Setup, "修仙世界，灵气枯竭。");
        assert!(instruction.contains("propose_codex"));
        assert!(instruction.contains("修仙世界，灵气枯竭。"));
    }

    fn context(content: &str) -> ChapterContext {
        ChapterContext {
            book_title: "长夜将明".to_string(),
            synopsis: Some("民国背景，主角沈砚追查一枚青铜钥匙。".to_string()),
            chapter_title: "雪夜来客".to_string(),
            chapter_index: 2,
            word_count: 1_200,
            chapter_content: content.to_string(),
            codex_block: String::new(),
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
    fn codex_block_is_injected_between_synopsis_and_chapter() {
        let mut ctx = context("沈砚推门进来。");
        ctx.codex_block = "· 陈默（角色，别名：老陈）：雪夜来访的旧友。".to_string();
        let messages = build_generation_messages(&ctx, GenerationAction::Continue, "", None, &[]);
        let user = &messages.last().expect("user").content;
        assert!(user.contains("【设定参考】\n· 陈默"));
        // 注入块应位于设定摘要之后、章节信息之前。
        let synopsis_pos = user.find("【设定摘要】").expect("synopsis");
        let codex_pos = user.find("【设定参考】").expect("codex");
        let chapter_pos = user.find("【当前章节】").expect("chapter");
        assert!(synopsis_pos < codex_pos && codex_pos < chapter_pos);
    }

    #[test]
    fn empty_codex_block_is_omitted() {
        let messages = build_generation_messages(
            &context("沈砚推门进来。"),
            GenerationAction::Continue,
            "",
            None,
            &[],
        );
        let user = &messages.last().expect("user").content;
        assert!(!user.contains("【设定参考】"));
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
