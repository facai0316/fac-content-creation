//! agent：生成编排。默认 direct 单次调用；需要多步工具的任务显式走 react loop。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::llm::{fit_context, ChatMessage, ChatRequest, ModelGateway, ToolDef};
use crate::shared::dto::ChatTurnDto;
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
    /// 执行成功后是否直接结束本轮 react 循环（提交卡类工具：一张卡即本轮完成）。
    fn is_final(&self) -> bool {
        false
    }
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
    /// 思考档位：None 跟随模型默认；"off"/"low"/"medium"/"high" 透传给网关。
    pub thinking_effort: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AgentOutcome {
    pub content: String,
    pub steps: usize,
    /// true = 工具轮次耗尽被截断（每轮都有工具调用直到 max_steps 用完），
    /// 前端据此展示「轮次耗尽」提示并允许继续。
    pub exhausted: bool,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    /// 本轮完整消息序列（system 之后的 history + 每轮 user/assistant/tool
    /// 消息，含收尾回答），供需要跨轮恢复上下文的调用方使用。
    pub messages: Vec<ChatMessage>,
}

/// 流式 react 循环的事件：`Thinking` 是推理模型的思考增量（独立于正文），
/// `Content` 是正文增量（原生通道，与工具调用天然分离）；
/// `ToolCallDelta` 是工具入参的流式累计增量（仅展示用，完整入参仍以
/// 轮末 `ToolCall` 为准；name 在首个含名增量前可能为空串）。
pub enum AgentStreamEvent<'a> {
    Thinking(&'a str),
    ToolCall { name: &'a str, input: &'a str },
    ToolCallDelta { name: &'a str, args: &'a str },
    ToolResult { name: &'a str, summary: &'a str, is_error: bool },
    Content(&'a str),
}

pub struct AgentService<G: ModelGateway> {
    gateway: G,
    tools: Vec<Box<dyn AgentTool>>,
    max_steps: usize,
}

/// react 循环的墙钟预算：步数上限挡不住「单轮思考数分钟」的慢模型，
/// 超预算强制收尾（exhausted），前端有「点击继续」入口。
const REACT_WALL_BUDGET: std::time::Duration = std::time::Duration::from_secs(600);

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

    /// 流式 react 循环：正文增量经原生通道直接以 `Content` 事件流出，
    /// 推理增量走 `Thinking`；工具调用从 `ChatResponse.tool_calls`（独立
    /// 于正文的通道）取出，以 `ToolCall`/`ToolResult` 事件通知。`cancel`
    /// 为 Some 时在事件间隙与增量处检查，取消后保留已流出内容。
    pub fn run_stream(
        &self,
        task: AgentTask,
        cancel: Option<Arc<AtomicBool>>,
        on_event: &mut dyn FnMut(AgentStreamEvent<'_>),
    ) -> AppResult<AgentOutcome> {
        if self.tools.is_empty() {
            return Err(AppError::Validation(
                "react 模式需要至少注册一个工具".to_string(),
            ));
        }
        let is_cancelled =
            || cancel.as_ref().is_some_and(|flag| flag.load(Ordering::Relaxed));
        let mut messages = vec![
            ChatMessage::system(self.react_system(task.system.as_deref())),
        ];
        messages.extend(task.history);
        messages.push(ChatMessage::user(task.prompt));
        let mut last_content = String::new();
        let mut prompt_tokens = 0u32;
        let mut completion_tokens = 0u32;
        let loop_started = std::time::Instant::now();

        for step in 1..=self.max_steps {
            if loop_started.elapsed() >= REACT_WALL_BUDGET {
                tracing::warn!(
                    step,
                    budget_secs = REACT_WALL_BUDGET.as_secs(),
                    "墙钟预算耗尽，本轮前强制收尾（exhausted）"
                );
                break;
            }
            tracing::info!(
                step,
                max_steps = self.max_steps,
                model = %task.model,
                messages = messages.len(),
                "react 轮次开始"
            );
            let round_started = std::time::Instant::now();
            // 三个回调都要触发 on_event，用 RefCell 共享可变借用。
            let sink = std::cell::RefCell::new(&mut *on_event);
            // 入参流式增量按 call_id 聚合：供应商的首个增量可能不带工具名，
            // 以累计口径转发（name 更新为最新已知值）。
            let mut streaming_calls: std::collections::HashMap<String, (String, String)> =
                std::collections::HashMap::new();
            let response = self.gateway.chat_stream(
                ChatRequest {
                    model: task.model.clone(),
                    temperature: task.temperature,
                    messages: fit_context(messages.clone(), task.context_window),
                    tools: self.tool_defs(),
                    cancel: cancel.clone(),
                    thinking_effort: task.thinking_effort.clone(),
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
                &mut |call_id, name, args| {
                    let entry = streaming_calls
                        .entry(call_id.to_string())
                        .or_insert_with(|| (String::new(), String::new()));
                    if !name.is_empty() {
                        entry.0 = name.to_string();
                    }
                    entry.1 = args.to_string();
                    if !entry.0.is_empty() {
                        sink.borrow_mut()(AgentStreamEvent::ToolCallDelta {
                            name: &entry.0,
                            args: &entry.1,
                        });
                    }
                },
            )?;
            tracing::info!(
                step,
                elapsed_ms = round_started.elapsed().as_millis() as u64,
                content_chars = response.content.chars().count(),
                tool_calls = response.tool_calls.len(),
                prompt_tokens = response.prompt_tokens.unwrap_or(0),
                completion_tokens = response.completion_tokens.unwrap_or(0),
                "react 轮次结束"
            );
            prompt_tokens += response.prompt_tokens.unwrap_or(0);
            completion_tokens += response.completion_tokens.unwrap_or(0);
            last_content = response.content.clone();

            // 中断：保留已流出的正文（可能为空）。
            if is_cancelled() {
                tracing::info!(step, content_chars = last_content.chars().count(), "运行被取消，返回部分内容");
                let mut messages = messages;
                if !last_content.trim().is_empty() {
                    messages.push(ChatMessage::assistant(last_content.clone()));
                }
                return Ok(AgentOutcome {
                    content: last_content,
                    steps: step,
                    exhausted: false,
                    prompt_tokens,
                    completion_tokens,
                    messages,
                });
            }

            // 原生工具通道没有调用：本轮就是最终回答。
            if response.tool_calls.is_empty() {
                if last_content.trim().is_empty() {
                    // 上游断流在 llm 层表现为 Ok(空响应)：这里是它在编排层的落点，
                    // 前端会收到"成功但空内容"。出现该日志优先查 genai 断流记录。
                    tracing::warn!(
                        step,
                        "本轮无工具调用且正文为空：疑似上游流提前断流返回空响应（静默失败特征）"
                    );
                }
                tracing::info!(step, "模型给出最终回答，react 循环收尾");
                let mut messages = messages;
                if !last_content.trim().is_empty() {
                    messages.push(ChatMessage::assistant(last_content.clone()));
                }
                return Ok(AgentOutcome {
                    content: last_content,
                    steps: step,
                    exhausted: false,
                    prompt_tokens,
                    completion_tokens,
                    messages,
                });
            }

            // 逐个执行工具调用并外发事件，结果以 Tool 消息按调用 id 回传。
            // 单个工具失败不终止整轮：把失败原因当结果回灌，让模型修正重试。
            // final 工具（提交卡）执行成功即本轮完成：不再执行后续调用，直接收尾。
            let mut final_after_tools = false;
            let mut tool_messages = Vec::new();
            for call in &response.tool_calls {
                let input = call.arguments.to_string();
                let input_chars = input.chars().count();
                on_event(AgentStreamEvent::ToolCall {
                    name: &call.name,
                    input: &input,
                });
                tracing::info!(
                    step,
                    tool = %call.name,
                    call_id = %call.id,
                    input_chars,
                    "工具调用开始"
                );
                let tool_started = std::time::Instant::now();
                let (observation, is_error) = match self.tools.iter().find(|t| t.name() == call.name)
                {
                    None => {
                        tracing::warn!(
                            step,
                            tool = %call.name,
                            call_id = %call.id,
                            "工具调用失败：未注册的工具"
                        );
                        (
                            format!(
                                "未注册的工具：{}。请对照系统提示里的可用工具重试。",
                                call.name
                            ),
                            true,
                        )
                    }
                    Some(tool) => {
                        let is_final_tool = tool.is_final();
                        match tool.call(&input) {
                            Ok(output) => {
                                tracing::info!(
                                    step,
                                    tool = %call.name,
                                    call_id = %call.id,
                                    elapsed_ms = tool_started.elapsed().as_millis() as u64,
                                    output_chars = output.chars().count(),
                                    is_final = is_final_tool,
                                    "工具执行成功"
                                );
                                if is_final_tool {
                                    final_after_tools = true;
                                }
                                (output, false)
                            }
                            Err(error) => {
                                tracing::warn!(
                                    step,
                                    tool = %call.name,
                                    call_id = %call.id,
                                    elapsed_ms = tool_started.elapsed().as_millis() as u64,
                                    error = %error,
                                    "工具执行失败（失败原因将回灌给模型重试）"
                                );
                                (
                                    format!("工具执行失败：{error}。请修正入参后重试。"),
                                    true,
                                )
                            }
                        }
                    }
                };
                let summary = clip_chars(&observation, TOOL_RESULT_SUMMARY_CHARS);
                on_event(AgentStreamEvent::ToolResult {
                    name: &call.name,
                    summary: &summary,
                    is_error,
                });
                if final_after_tools {
                    break;
                }
                tool_messages.push(ChatMessage::tool_response(call.id.clone(), observation));
            }
            if final_after_tools {
                tracing::info!(step, "final 工具提交成功，本轮完成");
                let mut messages = messages;
                // 补上本轮的助手工具调用消息与已执行的工具结果，下一 turn
                // 恢复上下文时对话序列完整。
                messages.push(ChatMessage::assistant_with_tool_calls(
                    response.content.clone(),
                    response.tool_calls.clone(),
                ));
                messages.extend(tool_messages);
                return Ok(AgentOutcome {
                    content: last_content,
                    steps: step,
                    exhausted: false,
                    prompt_tokens,
                    completion_tokens,
                    messages,
                });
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
        tracing::warn!(
            steps = self.max_steps,
            "react 轮次耗尽，强制收尾（exhausted）"
        );
        Ok(AgentOutcome {
            content: last_content,
            steps: self.max_steps,
            exhausted: true,
            prompt_tokens,
            completion_tokens,
            messages,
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

/// 喂给模型的本章上下文。作战图、事实、剧情线与知情边界都装在
/// `brief` 里，由 commands 层经 codex 装配器产出。
#[derive(Debug, Clone)]
pub struct ChapterContext {
    pub book_title: String,
    pub synopsis: Option<String>,
    pub chapter_title: String,
    pub chapter_index: i64,
    pub word_count: i64,
    pub chapter_content: String,
    /// 本章装配简报（codex::Brief）。
    pub brief: crate::codex::Brief,
    /// 文风段正文（codex::style 渲染产出，空 = 未配置）。
    pub style: String,
}

/// 正文尾部预算：够模型接上语气，又不至于把上下文窗口吃满。
pub const TAIL_CHARS: usize = 2_000;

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

fn task_instruction(prompt: &str, writing: bool) -> String {
    if prompt.trim().is_empty() {
        if writing {
            "结合当前章节已写的内容与设定，接着正文末尾往下写本章接下来的正文，\
通过 continue_writing 提交；动笔前需要核实设定或前后文时先用检索工具查询。"
                .to_string()
        } else {
            "结合当前章节，给作者下一步写作建议。".to_string()
        }
    } else {
        prompt.to_string()
    }
}

/// 装配一次生成的消息列表：system（纪律 + 文风占位）+ 历史 + 带分层
/// Brief 的 user。文本结构由 codex::layers 统一渲染。
/// `segment_blocks` 是偷懒模式的分段上下文三块（空串 = 非分段轮）。
pub fn build_generation_messages(
    context: &ChapterContext,
    prompt: &str,
    history: &[ChatTurnDto],
    writing: bool,
    segment_blocks: &str,
) -> Vec<ChatMessage> {
    let tail = tail_slice(&context.chapter_content, TAIL_CHARS);
    let tail = if tail.trim().is_empty() {
        "（本章还没有正文）"
    } else {
        tail
    };
    let chapter_line = format!(
        "第 {index} 章 {chapter} · 已写 {words} 字",
        index = context.chapter_index,
        chapter = context.chapter_title,
        words = context.word_count,
    );
    let task = task_instruction(prompt, writing);
    let render_ctx = crate::codex::RenderContext {
        book_title: &context.book_title,
        synopsis: context.synopsis.as_deref(),
        chapter_line: &chapter_line,
        tail,
        segment_blocks,
        task: &task,
    };

    let mut messages = vec![ChatMessage::system(crate::codex::render_system(Some(
        &context.style,
    )))];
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
    messages.push(ChatMessage::user(crate::codex::render_user(
        &context.brief,
        &render_ctx,
    )));
    messages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{ChatRequest, ChatResponse, ModelGateway, ToolCallOut};
    use crate::shared::dto::{CodexFactDto, CodexThreadDto};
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
        /// 入参流式增量：(call_id, name, 累计入参)，在轮末 tool_calls 之前触发。
        tool_arg_deltas: Vec<(String, String, String)>,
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
                tool_arg_deltas: Vec::new(),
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
            on_tool_args: &mut dyn FnMut(&str, &str, &str),
        ) -> AppResult<ChatResponse> {
            let round = self
                .rounds
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(MockRound {
                    deltas: Vec::new(),
                    reasoning: Vec::new(),
                    tool_arg_deltas: Vec::new(),
                    tool_calls: Vec::new(),
                });
            for delta in &round.reasoning {
                on_reasoning(delta);
            }
            for (call_id, name, args) in &round.tool_arg_deltas {
                on_tool_args(call_id, name, args);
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

    /// final 工具：执行成功即结束本轮循环（提交卡语义）。
    struct FinalTool;

    impl AgentTool for FinalTool {
        fn name(&self) -> &str {
            "final_tool"
        }

        fn description(&self) -> &str {
            "提交后本轮完成"
        }

        fn call(&self, _input: &str) -> AppResult<String> {
            Ok("已提交".to_string())
        }

        fn is_final(&self) -> bool {
            true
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
            thinking_effort: None,
        }
    }

    #[test]
    fn run_stream_emits_reasoning_tool_events_then_content() {
        // 第一轮：推理增量 + 原生工具调用（与正文分离）；第二轮：纯正文增量。
        let gateway = StreamMockGateway::new(vec![
            MockRound {
                deltas: vec![],
                reasoning: vec!["用户想写开头，先取设定。".to_string()],
                tool_arg_deltas: Vec::new(),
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
            .run_stream(stream_task(), None, &mut |event| {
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
                    AgentStreamEvent::ToolCallDelta { name, args } => {
                        log.push(("tool_delta".into(), format!("{name}:{args}")))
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
    fn run_stream_aggregates_tool_arg_deltas_by_call_id() {
        // 入参流式：首个增量不带工具名（空串），后续带名——事件按 call_id
        // 聚合，name 用最新已知值，args 为累计口径原样转发。
        let gateway = StreamMockGateway::new(vec![MockRound {
            deltas: vec![],
            reasoning: vec![],
            tool_arg_deltas: vec![
                ("call-1".to_string(), String::new(), "{\"text\":\"雨\"".to_string()),
                (
                    "call-1".to_string(),
                    "rewrite_text".to_string(),
                    "{\"text\":\"雨夜\"".to_string(),
                ),
            ],
            tool_calls: vec![ToolCallOut {
                id: "call-1".to_string(),
                name: "rewrite_text".to_string(),
                arguments: serde_json::json!({"text": "雨夜"}),
            }],
        }]);
        let service = AgentService::new(gateway).with_tools(vec![Box::new(EchoTool)]);
        let mut deltas = Vec::new();
        service
            .run_stream(stream_task(), None, &mut |event| {
                if let AgentStreamEvent::ToolCallDelta { name, args } = event {
                    deltas.push((name.to_string(), args.to_string()));
                }
            })
            .expect("流式 react 完成");
        // 首个增量无工具名被丢弃（commands 层无从判断是不是卡片工具），
        // 具名后的增量原样转发。
        assert_eq!(
            deltas,
            vec![("rewrite_text".to_string(), "{\"text\":\"雨夜\"".to_string())]
        );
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
            .run_stream(stream_task(), None, &mut |event| {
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
        let cancelled = Arc::new(AtomicBool::new(true));
        let outcome = service
            .run_stream(stream_task(), Some(Arc::clone(&cancelled)), &mut |_| {})
            .expect("取消不是错误");
        assert_eq!(outcome.content, "");
        assert_eq!(outcome.steps, 1);
    }

    #[test]
    fn run_stream_ends_after_final_tool_even_with_more_calls_pending() {
        // 第一轮同时给出 final 工具与后续调用：final 工具执行成功即收尾，
        // 不再执行剩余调用，也不进入第二轮，轮次不记为耗尽。
        let gateway = StreamMockGateway::new(vec![
            MockRound {
                deltas: vec![],
                reasoning: vec![],
                tool_arg_deltas: Vec::new(),
                tool_calls: vec![
                    ToolCallOut {
                        id: "call-1".to_string(),
                        name: "final_tool".to_string(),
                        arguments: serde_json::json!({"text": "续写内容"}),
                    },
                    ToolCallOut {
                        id: "call-2".to_string(),
                        name: "final_tool".to_string(),
                        arguments: serde_json::json!({"text": "多余的第二次提交"}),
                    },
                ],
            },
            StreamMockGateway::text_round(vec!["不该到达的第二轮"]),
        ]);
        let service = AgentService::new(gateway)
            .with_tools(vec![Box::new(FinalTool)])
            .with_max_steps(4);
        let mut tool_calls = Vec::new();
        let outcome = service
            .run_stream(stream_task(), None, &mut |event| {
                if let AgentStreamEvent::ToolCall { name, .. } = event {
                    tool_calls.push(name.to_string());
                }
            })
            .expect("final 工具收尾应生效");
        assert_eq!(tool_calls, vec!["final_tool"]);
        assert_eq!(outcome.steps, 1);
        assert!(!outcome.exhausted);
    }

    fn context(content: &str) -> ChapterContext {
        ChapterContext {
            book_title: "长夜将明".to_string(),
            synopsis: Some("民国背景，主角沈砚追查一枚青铜钥匙。".to_string()),
            chapter_title: "雪夜来客".to_string(),
            chapter_index: 2,
            word_count: 1_200,
            chapter_content: content.to_string(),
            brief: crate::codex::Brief::default(),
            style: String::new(),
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
        let messages = build_generation_messages(&context("沈砚推门进来。"), "", &[], false, "");
        let user = &messages.last().expect("user").content;
        assert!(user.contains("《长夜将明》"));
        assert!(user.contains("第 2 章 雪夜来客"));
        assert!(user.contains("沈砚推门进来。"));
        assert!(!user.contains("待润色片段"));
    }

    #[test]
    fn message_sections_follow_planned_order() {
        // 分层 Brief 各节按计划顺序出现：作品 → 基石设定 → 本章刚发生变化 →
        // 本章相关事实 → 待处理剧情线 → 知情边界 → 前情 → 本章计划 →
        // 正文最近内容 → 任务。
        let mut ctx = context("沈砚推门进来。");
        ctx.brief.cornerstone = vec![CodexFactDto {
            id: "f1".to_string(),
            book_id: "b1".to_string(),
            entity_id: None,
            text: "故事发生在架空王朝大梁".to_string(),
            facet: "rule".to_string(),
            slot: None,
            limits: None,
            from_chapter_id: None,
            to_chapter_id: None,
            source_chapter_id: None,
            evidence: String::new(),
            origin: "manual".to_string(),
            locked: false,
            is_pinned: true,
            created_at: String::new(),
            updated_at: String::new(),
        }];
        ctx.brief.fresh = vec!["沈砚：状态 目标→查清钥匙下落".to_string()];
        ctx.brief.facts = vec![crate::codex::EntityFacts {
            entity_id: "e1".to_string(),
            name: "沈砚".to_string(),
            category: "character".to_string(),
            summary: "追查青铜钥匙的主角".to_string(),
            facts: Vec::new(),
            states: Vec::new(),
            relations: Vec::new(),
        }];
        ctx.brief.threads = vec![CodexThreadDto {
            id: "t1".to_string(),
            book_id: "b1".to_string(),
            kind: "foreshadow".to_string(),
            title: "青铜钥匙的来历".to_string(),
            summary: "第 3 章埋下，第 5 章到期".to_string(),
            parties: vec![],
            planted_chapter_id: None,
            due_chapter_id: None,
            status: "open".to_string(),
            last_beat_chapter_id: None,
            delivered_chapter_id: None,
            beats: vec![],
            created_at: String::new(),
            updated_at: String::new(),
        }];
        ctx.brief.knowledge.known = vec![crate::codex::KnowledgeLine {
            who: "沈砚".to_string(),
            target: "事实「顾青是内应」".to_string(),
        }];
        ctx.brief.recap.previous_summary = Some("上一章沈砚得到半张地图。".to_string());
        ctx.brief.plan = Some(crate::codex::ChapterPlanBrief {
            intent: "接上前章，揭开地图来历".to_string(),
            goal: "沈砚找到钥匙".to_string(),
            cast: vec!["沈砚".to_string()],
            location: None,
            threads: vec![],
            ending_mood: "紧张".to_string(),
        });
        let messages = build_generation_messages(&ctx, "", &[], false, "");
        let system = &messages.first().expect("system").content;
        assert!(system.contains("[角色与纪律]"));
        assert!(system.contains("知情边界"));
        let user = &messages.last().expect("user").content;
        let order = [
            "【作品】",
            "【基石设定】",
            "【本章刚发生变化】",
            "【本章相关事实】",
            "【待处理剧情线】",
            "【知情边界】",
            "【前情】",
            "【本章计划】",
            "【正文最近内容】",
            "【任务】",
        ]
        .iter()
        .map(|header| user.find(header).unwrap_or_else(|| panic!("缺少 {header}")))
        .collect::<Vec<_>>();
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(order, sorted, "各节应按计划顺序排列");
    }

    #[test]
    fn history_turns_keep_order() {
        let messages = build_generation_messages(
            &context("原文。"),
            "接着说",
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
            false,
            "",
        );
        assert_eq!(messages.len(), 4);
        assert!(matches!(messages[1].role, crate::llm::Role::User));
        assert!(matches!(messages[2].role, crate::llm::Role::Assistant));
        let user = &messages.last().expect("user").content;
        assert!(user.contains("接着说"));
    }
}
