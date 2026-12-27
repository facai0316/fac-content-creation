//! 正文流水线（ADR 0007/0008）：运行状态机、决策日志与 Agent 推进循环。
//!
//! 分层说明：Tier / RunState / LogEntry / ProseRunDto 定义在 shared::dto
//! （events 与前端共用），这里按计划语义 re-export。ADR 0008 之后推进
//! 不再是固定脚本，而是**后端持有的 Agent 任务（turn）循环**：每个 turn
//! 里编排 Agent 自由检索并调用编排工具（write_beat / offer_outlines /
//! generate_card，见 `agent_tools`）；turn 结束后按运行状态决定是否继续
//! 下一 turn 或停在等待点。编排工具内部复用出文、审核与入稿逻辑
//! （`assemble_draft_context` / `review_draft` / `land_beat`），保证质量
//! 底线与 0007 完全一致。
//!
//! `advance_core` 纯函数形态，不依赖 AppContext，测试可以直接喂假网关；
//! `AppContext::advance_prose_run` 只负责解析两个槽位的网关、登记取消令牌
//! 并转发给 advance_core。

pub mod agent_tools;
pub mod context;
pub mod outlines;
pub mod prompts;
pub mod review;

pub use crate::shared::dto::{LogEntry, ProseRunDto, RunState, Tier};
pub use context::{BeatView, CardSnapshot};
pub use outlines::OutlineOption;
pub use review::ReviewIssue;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::agent::{AgentService, AgentStreamEvent};
use crate::llm::{ChatMessage, ChatRequest, ModelGateway, Role};
use crate::shared::dto::ModelSlot;
use crate::shared::error::{AppError, AppResult};
use crate::shared::events::{ProseStep, ProseUpdate};
use crate::shared::now_iso;
use crate::store::prose_run::{self, ProseRunRecord};
use crate::store::{chapter, Store};

use super::assemble_research_tools;
use super::AppContext;

/// 单拍修订轮数封顶。
pub const MAX_REVISION_ROUNDS: usize = 2;

/// 单次推进调用里的回合上限：正常流程远用不到（每个 turn 都有实质进展），
/// 只兜编排 Agent 的病态循环（反复检索不出活）。
const MAX_TURNS_PER_ADVANCE: usize = 16;

// ---------- 出文增量节流（与思考/卡片流式同一套参数：80 字或 150ms） ----------

const CHUNK_DELTA_CHARS: usize = 80;
const CHUNK_DELTA_INTERVAL: Duration = Duration::from_millis(150);

/// 出文增量的双重缓冲节流：攒够 80 字或距上次发送超过 150ms 才放行一次。
pub(crate) struct ChunkThrottle {
    buf: String,
    last_emit: Instant,
}

impl ChunkThrottle {
    fn new() -> Self {
        Self {
            buf: String::new(),
            last_emit: Instant::now(),
        }
    }

    fn push(&mut self, delta: &str, beat: u64, on_chunk: &mut dyn FnMut(u64, &str)) {
        self.buf.push_str(delta);
        if self.buf.chars().count() >= CHUNK_DELTA_CHARS
            || self.last_emit.elapsed() >= CHUNK_DELTA_INTERVAL
        {
            self.flush(beat, on_chunk);
        }
    }

    fn flush(&mut self, beat: u64, on_chunk: &mut dyn FnMut(u64, &str)) {
        if !self.buf.is_empty() {
            on_chunk(beat, &self.buf);
            self.buf.clear();
        }
        self.last_emit = Instant::now();
    }
}

/// 思考流式（与讨论模式 stream_react 同款）：4000 字滑动窗口 + 80 字/150ms
/// 双重节流。`emit` 收到 (label, detail, total_chars, elapsed_ms)。
pub(crate) struct ThinkingStream {
    label: String,
    buf: String,
    total: u64,
    started: Instant,
    last_len: u64,
    last_emit: Instant,
}

impl ThinkingStream {
    const WINDOW_CHARS: usize = 4_000;
    const DELTA_CHARS: u64 = 80;
    const DELTA_INTERVAL: Duration = Duration::from_millis(150);

    pub(crate) fn new(label: &str) -> Self {
        Self {
            label: label.to_string(),
            buf: String::new(),
            total: 0,
            started: Instant::now(),
            last_len: 0,
            last_emit: Instant::now(),
        }
    }

    /// 回合/阶段边界：窗口与活性计数清零。
    pub(crate) fn reset(&mut self) {
        self.buf.clear();
        self.total = 0;
        self.last_len = 0;
        self.started = Instant::now();
        self.last_emit = Instant::now();
    }

    pub(crate) fn push(&mut self, delta: &str, emit: &mut dyn FnMut(&str, &str, u64, u64)) {
        self.total += delta.chars().count() as u64;
        self.buf.push_str(delta);
        let buf_len = self.buf.chars().count();
        if buf_len > Self::WINDOW_CHARS {
            let excess = buf_len - Self::WINDOW_CHARS;
            let cut = self
                .buf
                .char_indices()
                .nth(excess)
                .map(|(index, _)| index)
                .unwrap_or(self.buf.len());
            self.buf.replace_range(..cut, "");
        }
        if self.total > self.last_len
            && (self.total >= self.last_len + Self::DELTA_CHARS
                || self.last_emit.elapsed() >= Self::DELTA_INTERVAL)
        {
            self.last_len = self.total;
            self.last_emit = Instant::now();
            emit(&self.label, &self.buf, self.total, self.started.elapsed().as_millis() as u64);
        }
    }
}

// ---------- 决策日志 ----------

/// 修订计数口径（见 04）：找出该拍 `kind = "revise"` 且 `payload.reset = true`
/// 的最后一条日志，数它及之后的 `revise` 条数（含它自己）；没有 `reset`
/// 就数该拍全部 `revise` 条数。
pub fn revise_count(record: &ProseRunRecord, beat: u64) -> usize {
    let log = parse_log(&record.log);
    let same_beat: Vec<&LogEntry> = log
        .iter()
        .filter(|entry| entry.beat == beat && entry.kind == "revise")
        .collect();
    let reset_at = same_beat.iter().rposition(|entry| {
        entry
            .payload
            .get("reset")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    });
    match reset_at {
        Some(pos) => same_beat.len() - pos,
        None => same_beat.len(),
    }
}

/// 往日志末尾追加一条：seq 取现有最大值加 1，并刷新 updated_at。
pub fn append_log(record: &mut ProseRunRecord, kind: &str, beat: u64, payload: Value) {
    let mut log = parse_log(&record.log);
    let seq = log.iter().map(|entry| entry.seq).max().unwrap_or(0) + 1;
    log.push(LogEntry {
        seq,
        kind: kind.to_string(),
        beat,
        payload,
    });
    record.log = serde_json::to_string(&log).unwrap_or_else(|_| record.log.clone());
    record.updated_at = now_iso();
}

/// 某一拍最近一条指定类型的日志。
///
/// 与计划签名的差异：日志以 JSON 文本存在记录里，解析结果无法以
/// `&LogEntry` 借用形式挂到 `&ProseRunRecord` 的生命周期上，因此返回克隆。
pub fn last_entry(record: &ProseRunRecord, kind: &str, beat: u64) -> Option<LogEntry> {
    parse_log(&record.log)
        .into_iter()
        .rev()
        .find(|entry| entry.kind == kind && entry.beat == beat)
}

/// 终态：Finished 或 Blocked。
pub fn is_terminal(state: RunState) -> bool {
    matches!(state, RunState::Finished | RunState::Blocked)
}

/// 运行记录转 DTO：beat_count 取卡快照里的节拍数。
pub fn to_dto(record: &ProseRunRecord) -> ProseRunDto {
    let beat_count = CardSnapshot::parse(&record.card_snapshot).beats.len();
    ProseRunDto {
        id: record.id.clone(),
        book_id: record.book_id.clone(),
        chapter_id: record.chapter_id.clone(),
        // 库里的枚举串只由本模块写入；解析失败按初始态兜底。
        tier: Tier::parse(&record.tier).unwrap_or(Tier::Daily),
        state: RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard),
        beat_index: record.beat_index.max(0) as u64,
        beat_count: beat_count as u64,
        sample_text: record.sample_text.clone(),
        log: parse_log(&record.log),
    }
}

fn parse_log(raw: &str) -> Vec<LogEntry> {
    serde_json::from_str(raw).unwrap_or_default()
}

pub(crate) fn beat_of(record: &ProseRunRecord) -> u64 {
    record.beat_index.max(0) as u64
}

// ---------- 网关抽象 ----------

/// 两个槽位各一个网关（ADR 0008 起为 Arc 共享形态）：出文与重写走 write，
/// 编排 Agent 与审核走 discuss。工具要满足 `AgentTool` 的 'static 约束，
/// 网关必须能在 `Arc` 里共享，因此返回 `Arc<dyn ModelGateway>`。
pub trait ProseGateways: Send + Sync {
    fn write(&self) -> Arc<dyn ModelGateway>;
    fn discuss(&self) -> Arc<dyn ModelGateway>;
    /// write 槽位的（模型名，温度，上下文窗口）。
    fn write_params(&self) -> (&str, f64, i64);
    /// discuss 槽位的（模型名，温度，上下文窗口）。
    fn discuss_params(&self) -> (&str, f64, i64);
}

/// 生产实现：两个槽位各持一个网关与模型参数。
pub struct PairedGateways {
    write: Arc<dyn ModelGateway>,
    discuss: Arc<dyn ModelGateway>,
    write_model: String,
    write_temperature: f64,
    write_context_window: i64,
    discuss_model: String,
    discuss_temperature: f64,
    discuss_context_window: i64,
}

impl ProseGateways for PairedGateways {
    fn write(&self) -> Arc<dyn ModelGateway> {
        Arc::clone(&self.write)
    }
    fn discuss(&self) -> Arc<dyn ModelGateway> {
        Arc::clone(&self.discuss)
    }
    fn write_params(&self) -> (&str, f64, i64) {
        (
            &self.write_model,
            self.write_temperature,
            self.write_context_window,
        )
    }
    fn discuss_params(&self) -> (&str, f64, i64) {
        (
            &self.discuss_model,
            self.discuss_temperature,
            self.discuss_context_window,
        )
    }
}

/// 推进循环与编排工具共享的两槽位参数（从 ProseGateways 取出一次）。
pub(crate) struct SlotGateways {
    pub write: Arc<dyn ModelGateway>,
    pub discuss: Arc<dyn ModelGateway>,
    pub write_model: String,
    pub write_temperature: f64,
    pub discuss_model: String,
    pub discuss_temperature: f64,
    pub discuss_context_window: i64,
}

// ---------- 推进循环的内部辅助 ----------

/// 落库并广播一次状态变化；chapter_content 仅在刚发生入稿时携带。
fn persist(
    store: &Store,
    record: &ProseRunRecord,
    on_update: &mut dyn FnMut(ProseUpdate),
) -> AppResult<()> {
    persist_with_chapter(store, record, on_update, None)
}

fn persist_with_chapter(
    store: &Store,
    record: &ProseRunRecord,
    on_update: &mut dyn FnMut(ProseUpdate),
    chapter_content: Option<String>,
) -> AppResult<()> {
    store.with_conn(|conn| prose_run::update_prose_run(conn, record))?;
    on_update(ProseUpdate {
        run: to_dto(record),
        chapter_content,
    });
    Ok(())
}

/// 改为 Blocked 并追加 blocked 日志（带原因）。
pub(crate) fn mark_blocked(
    store: &Store,
    record: &mut ProseRunRecord,
    on_update: &mut dyn FnMut(ProseUpdate),
    reason: &str,
) -> AppResult<()> {
    tracing::warn!(run_id = %record.id, beat = beat_of(record), reason, "流水线阻塞");
    record.state = RunState::Blocked.as_str().to_string();
    append_log(record, "blocked", beat_of(record), json!({ "reason": reason }));
    persist(store, record, on_update)
}

/// 取出该拍最近一条 review 日志里的问题清单。
fn issues_of_review(record: &ProseRunRecord, beat: u64) -> Vec<ReviewIssue> {
    last_entry(record, "review", beat)
        .and_then(|entry| entry.payload.get("issues").cloned())
        .and_then(|value| serde_json::from_value::<Vec<ReviewIssue>>(value).ok())
        .unwrap_or_default()
}

/// 入稿（任务 7）：取当前拍最近一条 draft 的文本写入正文并记 landed。
/// 文本为空时不入稿，改 Blocked（原因「出文为空」）。
/// `issues` 有值时 landed 条目加 passedReview: false 与问题清单。
/// 写正文与更新运行记录放在同一个数据库事务里：中断不会出现「正文已入稿
/// 而运行记录仍是 Reviewing」导致恢复后把这一拍写两遍。
/// 原位重写运行（日志第一条 choice 带 reviseOfRunId）不走追加，而是把
/// 来源运行的 last_inserted_text 定位到的段落整段替换。
pub(crate) fn land_beat(
    store: &Store,
    record: &mut ProseRunRecord,
    on_update: &mut dyn FnMut(ProseUpdate),
    issues: Option<Vec<ReviewIssue>>,
) -> AppResult<()> {
    let beat = beat_of(record);
    let text = last_entry(record, "draft", beat)
        .and_then(|entry| {
            entry
                .payload
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .map(|text| text.trim().to_string())
        .unwrap_or_default();
    if text.is_empty() {
        mark_blocked(store, record, on_update, "出文为空")?;
        return Ok(());
    }
    record.last_inserted_text = Some(text.clone());
    let passed_review = issues.is_none();
    let mut payload = json!({ "text": record.last_inserted_text.clone().unwrap_or_default() });
    if let Some(issues) = issues {
        payload["passedReview"] = Value::Bool(false);
        payload["issues"] = serde_json::to_value(&issues).unwrap_or(Value::Null);
    }
    append_log(record, "landed", beat, payload);
    tracing::info!(
        run_id = %record.id,
        beat,
        passed_review,
        chars = text.chars().count(),
        "本拍入稿"
    );
    record.state = RunState::Landed.as_str().to_string();
    let revise_source = prose_run::revise_source_run_id(&record.log);
    let new_content = store.with_conn(|conn| {
        let tx = conn.unchecked_transaction()?;
        let existing = chapter::find(&tx, &record.chapter_id)?
            .ok_or_else(|| AppError::NotFound(format!("章节 {}", record.chapter_id)))?;
        let mut content = existing.content;
        if let Some(source_id) = revise_source {
            let source = prose_run::find_prose_run(&tx, &source_id)?
                .ok_or_else(|| AppError::NotFound(format!("流水线运行 {source_id}")))?;
            let target = source
                .last_inserted_text
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
                .ok_or_else(|| AppError::Validation("没有可以重写的段落".to_string()))?;
            let position = content
                .rfind(&target)
                .ok_or_else(|| AppError::Validation("这段文字已被手动修改，无法原位重写".to_string()))?;
            content.replace_range(position..position + target.len(), &text);
        } else {
            if !content.is_empty() {
                content.push_str("\n\n");
            }
            content.push_str(&text);
        }
        chapter::set_content(&tx, &record.chapter_id, &content, &now_iso())?;
        prose_run::update_prose_run(&tx, record)?;
        tx.commit()?;
        Ok(content)
    })?;
    on_update(ProseUpdate {
        run: to_dto(record),
        chapter_content: Some(new_content),
    });
    Ok(())
}

/// 入稿后的状态流转（ADR 0008）：日常档一拍即完成；偷懒档进入下一拍的
/// 选梗概；全托档继续写下一拍。所有拍写完置 Finished。
pub(crate) fn advance_after_landing(record: &mut ProseRunRecord, tier: Tier) {
    let snapshot = CardSnapshot::parse(&record.card_snapshot);
    let total = snapshot.beats.len();
    if tier == Tier::Daily || beat_of(record) as usize + 1 >= total {
        record.state = RunState::Finished.as_str().to_string();
    } else {
        record.beat_index += 1;
        record.state = if tier == Tier::Auto {
            RunState::Writing.as_str().to_string()
        } else {
            RunState::Choosing.as_str().to_string()
        };
    }
}

/// 出文用的装配结果：所选梗概、封顶重开时的修改意见与打样。
/// WriteBeatTool 与模型审核共用此函数，保证模型审核看到出文者看到的装配。
/// 原位重写运行（日志第一条 choice 带 reviseOfRunId）在装配结果之外多带
/// 两块：【修改意见】（来自 choice 里的反馈）与【上一稿】（来源运行的
/// last_inserted_text）。
pub(crate) fn assemble_draft_context(
    store: &Store,
    record: &ProseRunRecord,
    snapshot: &CardSnapshot,
    beat_u: u64,
) -> AppResult<String> {
    let revise_source = prose_run::revise_source_run_id(&record.log);
    let choice = last_entry(record, "choice", beat_u)
        .map(|entry| entry.payload)
        .unwrap_or(Value::Null);
    // resolve_capped(revise) 的重写指令记在最近一条 revise 里；原位重写的
    // 意见记在第一条 choice 里。
    let revise_feedback = match revise_source {
        Some(_) => choice
            .get("feedback")
            .and_then(Value::as_str)
            .map(str::to_string),
        None => last_entry(record, "revise", beat_u).and_then(|entry| {
            entry
                .payload
                .get("feedback")
                .and_then(Value::as_str)
                .map(str::to_string)
        }),
    };
    let book_sample = store.with_conn(|conn| prose_run::latest_sample(conn, &record.book_id))?;
    let latest_sample = record
        .sample_text
        .clone()
        .filter(|text| !text.trim().is_empty())
        .or(book_sample);
    let mut user = store.with_conn(|conn| {
        context::assemble_beat_context(
            conn,
            &record.book_id,
            &record.chapter_id,
            snapshot,
            beat_u as usize,
            latest_sample.as_deref(),
            &choice,
            revise_feedback.as_deref(),
        )
    })?;
    if let Some(source_id) = revise_source {
        let previous = store
            .with_conn(|conn| prose_run::find_prose_run(conn, &source_id))?
            .and_then(|run| run.last_inserted_text)
            .unwrap_or_default();
        user.push_str(&format!("【上一稿】\n{previous}\n"));
    }
    Ok(user)
}

/// 当前拍的出文请求（DRAFT_SYSTEM + 装配结果；温度取 write 槽位模型记录）。
pub(crate) fn draft_request(
    model: &str,
    temperature: f64,
    user: String,
) -> ChatRequest {
    ChatRequest {
        model: model.to_string(),
        temperature,
        messages: vec![
            ChatMessage::system(prompts::DRAFT_SYSTEM.to_string()),
            ChatMessage::user(user),
        ],
        tools: Vec::new(),
        cancel: None,
        thinking_effort: None,
    }
}

/// 解析 outlines 日志里存的选项列表。
fn options_of(entry: &LogEntry) -> Vec<OutlineOption> {
    entry
        .payload
        .get("options")
        .cloned()
        .and_then(|value| serde_json::from_value::<Vec<OutlineOption>>(value).ok())
        .unwrap_or_default()
}

/// 取出 draft 日志里的正文。
pub(crate) fn text_of_draft(record: &ProseRunRecord, beat: u64) -> String {
    last_entry(record, "draft", beat)
        .and_then(|entry| {
            entry
                .payload
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default()
}

/// 出文后的两道审核（0007 §6）：先代码检查（黑名单/越界出场），再模型审核
/// （四项标准 + quote 逐字核验，Discuss 槽位）。审核输入与出文的装配结果
/// 完全一致，另附待审核正文；不放出文过程的对话，也不放上一稿。
/// 返回（合并问题清单, 代码问题, 被 quote 核验丢弃的条数）。
/// `on_reasoning` 接收审核模型的思考增量（流式外发用，不参与判定）。
pub(crate) fn review_draft(
    store: &Store,
    gateways: &SlotGateways,
    record: &ProseRunRecord,
    snapshot: &CardSnapshot,
    beat: u64,
    on_reasoning: &mut dyn FnMut(&str),
) -> AppResult<(Vec<ReviewIssue>, Vec<ReviewIssue>, usize)> {
    let view = snapshot
        .beats
        .get(beat as usize)
        .cloned()
        .ok_or_else(|| AppError::Internal(format!("节拍 {beat} 不在作战卡里")))?;
    let draft = text_of_draft(record, beat);
    let code_issues =
        store.with_conn(|conn| review::code_checks(conn, &record.book_id, &view, &draft))?;
    let mut review_user = assemble_draft_context(store, record, snapshot, beat)?;
    review_user.push_str(&format!("【待审核的正文】\n{draft}\n"));
    let review_request = ChatRequest {
        model: gateways.discuss_model.clone(),
        temperature: gateways.discuss_temperature,
        messages: vec![
            ChatMessage::system(prompts::REVIEW_SYSTEM.to_string()),
            ChatMessage::user(review_user),
        ],
        tools: Vec::new(),
        cancel: None,
        thinking_effort: None,
    };
    let outcome = review::model_review(gateways.discuss.as_ref(), &review_request, &draft, on_reasoning)?;
    let mut issues = code_issues.clone();
    issues.extend(outcome.issues);
    tracing::info!(
        run_id = %record.id,
        beat,
        issues = issues.len(),
        code_issues = code_issues.len(),
        dropped = outcome.dropped,
        "审核完成"
    );
    Ok((issues, code_issues, outcome.dropped))
}

// ---------- Agent 推进循环（ADR 0008） ----------

/// 推进一个运行，直到遇到等待点或终态。核心是**回合（turn）循环**：
/// 每个 turn 按运行状态给编排 Agent 一个任务提示（补卡 / 发梗概 / 写拍），
/// Agent 在 turn 内自由检索并调用编排工具；turn 结束后把消息历史存进
/// `agent_messages`，再按状态与进展决定继续或停。每次状态变化调用
/// on_update，出文时调用 on_chunk，思考/补卡产出等瞬时过程经 on_step
/// 外发（不落库，前端展示最新一条）。调用方必须已经通过 prose_try_acquire
/// 拿到占用。
pub fn advance_core(
    store: Arc<Store>,
    gateways: &dyn ProseGateways,
    run_id: &str,
    cancel: Option<Arc<AtomicBool>>,
    on_update: impl FnMut(ProseUpdate) + 'static,
    on_chunk: impl FnMut(u64, &str) + 'static,
    on_step: impl FnMut(ProseStep) + 'static,
) -> AppResult<ProseRunDto> {
    let record = store
        .with_conn(|conn| prose_run::find_prose_run(conn, run_id))?
        .ok_or_else(|| AppError::NotFound(format!("流水线运行 {run_id}")))?;
    let tier = Tier::parse(&record.tier).unwrap_or(Tier::Daily);
    tracing::info!(
        run_id = %record.id,
        tier = %record.tier,
        state = %record.state,
        beat = record.beat_index.max(0),
        "Agent 推进开始"
    );
    let (write_model, write_temperature, _) = gateways.write_params();
    let (discuss_model, discuss_temperature, discuss_context_window) = gateways.discuss_params();
    let slot_gateways = Arc::new(SlotGateways {
        write: gateways.write(),
        discuss: gateways.discuss(),
        write_model: write_model.to_string(),
        write_temperature,
        discuss_model: discuss_model.to_string(),
        discuss_temperature,
        discuss_context_window,
    });
    let shared = Arc::new(agent_tools::SharedAdvance {
        store: Arc::clone(&store),
        gateways: Arc::clone(&slot_gateways),
        run_id: run_id.to_string(),
        record: std::sync::Mutex::new(record),
        on_update: std::sync::Mutex::new(Box::new(on_update)),
        on_chunk: std::sync::Mutex::new(Box::new(on_chunk)),
        on_step: std::sync::Mutex::new(Box::new(on_step)),
        cancel: cancel.clone(),
        tier,
    });

    // 检索工具与编排工具并列装配（讨论模式同款检索工具，不含改写卡）。
    let (book_id, chapter_id) = {
        let record = shared.record.lock().unwrap();
        (record.book_id.clone(), record.chapter_id.clone())
    };
    let (chapter_no, chapter_content) = store.with_conn(|conn| {
        let ch = chapter::find(conn, &chapter_id)?
            .ok_or_else(|| AppError::NotFound(format!("章节 {chapter_id}")))?;
        Ok(((ch.order_index + 1) as usize, ch.content.clone()))
    })?;
    let mut tools = assemble_research_tools(
        Arc::clone(&store),
        &book_id,
        chapter_no,
        &chapter_content,
    );
    tools.push(Box::new(agent_tools::WriteBeatTool::new(Arc::clone(&shared))));
    tools.push(Box::new(agent_tools::OfferOutlinesTool::new(Arc::clone(
        &shared,
    ))));
    tools.push(Box::new(agent_tools::GenerateCardTool::new(Arc::clone(
        &shared,
    ))));

    // 编排 Agent：discuss 槽位；最大步数按档位放宽（0008 §2），防提前收尾。
    let max_steps = if tier == Tier::Auto { 64 } else { 24 };
    let service = AgentService::new(Arc::clone(&slot_gateways.discuss))
        .with_tools(tools)
        .with_max_steps(max_steps);
    let system = format!(
        "{}\n\n当前书籍 ID：{}。设定集查询工具入参里的 book_id 一律用这个值。",
        prompts::ORCHESTRATION_SYSTEM,
        book_id
    );

    let mut turns = 0usize;
    loop {
        // 取消：与旧实现一致，先重读 fresh（取消命令已落库时避免重复日志）。
        if shared.is_cancelled() {
            let fresh = store.with_conn(|conn| prose_run::find_prose_run(conn, run_id))?;
            let mut record = shared.record.lock().unwrap();
            match fresh {
                Some(fresh) if is_terminal(RunState::parse(&fresh.state).unwrap_or(RunState::Blocked)) => {
                    *record = fresh;
                    break Ok(to_dto(&record));
                }
                _ => {
                    let beat = beat_of(&record);
                    record.state = RunState::Blocked.as_str().to_string();
                    append_log(&mut record, "blocked", beat, json!({ "reason": "用户取消" }));
                    shared.persist_locked(&record)?;
                    break Ok(to_dto(&record));
                }
            }
        }

        // Landed 的收尾流转（resolve_capped(accept) 后到达这里）。
        {
            let mut record = shared.record.lock().unwrap();
            if RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard) == RunState::Landed
            {
                advance_after_landing(&mut record, tier);
                shared.persist_locked(&record)?;
            }
        }

        // 状态归一与回合任务判定：旧运行状态（Drafting/Reviewing/Revising）
        // 恢复时一律归一为 Writing 重新出文；全托档的 Choosing 也直接开写。
        let kind = {
            let mut record = shared.record.lock().unwrap();
            let state = RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard);
            if matches!(
                state,
                RunState::Drafting | RunState::Reviewing | RunState::Revising
            ) || (state == RunState::Choosing && tier == Tier::Auto)
            {
                record.state = RunState::Writing.as_str().to_string();
                shared.persist_locked(&record)?;
            }
            let snapshot = CardSnapshot::parse(&record.card_snapshot);
            let total = snapshot.beats.len();
            let beat = beat_of(&record) as usize;
            if !snapshot.beats.is_empty() && beat >= total {
                // 防御：节拍序号越界按完成收尾，不留悬挂运行。
                record.state = RunState::Finished.as_str().to_string();
                shared.persist_locked(&record)?;
                agent_tools::TurnKind::Stop
            } else {
                agent_tools::plan_turn(&record, tier, &snapshot)
            }
        };

        let (prompt, task_label) = {
            let record = shared.record.lock().unwrap();
            let snapshot = CardSnapshot::parse(&record.card_snapshot);
            let total = snapshot.beats.len();
            let beat = beat_of(&record) as usize;
            match &kind {
                agent_tools::TurnKind::Stop => break Ok(to_dto(&record)),
                agent_tools::TurnKind::FillCard => (
                    format!(
                        "本章还没有作战卡。调用 generate_card 补卡（intent：{}）。",
                        snapshot.note.trim()
                    ),
                    "补作战卡",
                ),
                agent_tools::TurnKind::OfferOutlines => (
                    format!(
                        "为第 {}/{} 拍提供走向：调用 offer_outlines 给 3~5 个梗概（每条一两句，偏离作战卡的标注 offPlan）。",
                        beat + 1,
                        total
                    ),
                    "提供梗概",
                ),
                agent_tools::TurnKind::WriteBeat { recovery } => match recovery {
                    Some(feedback) => (
                        format!(
                            "上一稿未通过审核。作者意见：{feedback}。调用 write_beat 重写当前拍。"
                        ),
                        "按作者意见重写本拍",
                    ),
                    None => {
                        let mut prompt = format!(
                            "当前第 {}/{} 拍。调用 write_beat 写这一拍（notes 里给出本拍走向要点与写手需要注意的点）。",
                            beat + 1,
                            total
                        );
                        if tier == Tier::Auto {
                            prompt.push_str("写完一拍后继续调用 write_beat 写下一拍，直到所有拍完成。");
                        }
                        (prompt, "写出本拍")
                    }
                },
            }
        };
        turns += 1;
        if turns > MAX_TURNS_PER_ADVANCE {
            tracing::warn!(run_id = %run_id, turns, "回合数超限，停止推进（可用恢复继续）");
            let record = shared.record.lock().unwrap();
            break Ok(to_dto(&record));
        }

        // 进度基线：turn 结束后没有实质进展（没写卡、没发梗概、没入稿）
        // 就停，避免编排 Agent 病态循环空转。
        let baseline = {
            let record = shared.record.lock().unwrap();
            (
                record.log.len(),
                record.beat_index,
                record.state.clone(),
                record.agent_messages.len(),
            )
        };

        // 恢复上下文：上一 turn 的消息历史（去掉 system，run_stream 会重新注入）。
        let history: Vec<ChatMessage> = {
            let record = shared.record.lock().unwrap();
            serde_json::from_str::<Vec<ChatMessage>>(&record.agent_messages)
                .unwrap_or_default()
                .into_iter()
                .filter(|message| message.role != Role::System)
                .collect()
        };
        let gateways = &slot_gateways;
        let task = crate::agent::AgentTask {
            model: gateways.discuss_model.clone(),
            temperature: gateways.discuss_temperature,
            context_window: gateways.discuss_context_window,
            system: Some(system.clone()),
            prompt,
            history,
            thinking_effort: None,
        };
        tracing::info!(run_id = %run_id, turn = turns, task = task_label, "Agent 回合开始");

        // 回合内的思考/正文增量不落库：思考经滑动窗口节流后以 prose://step
        // 外发，工具调用以 agentStep 日志外发，收尾叙述在回合结束时整段追加
        // 一条（流式期间先以 narration 步骤展示）。
        let mut content_buf = String::new();
        let mut narration_last_emit = Instant::now();
        let mut thinking = ThinkingStream::new("思考");
        let shared_for_events = Arc::clone(&shared);
        let outcome = service.run_stream(task, shared.cancel.clone(), &mut |event| {
            match event {
                AgentStreamEvent::Thinking(delta) => {
                    let shared = Arc::clone(&shared_for_events);
                    thinking.push(delta, &mut |label, detail, total, elapsed| {
                        shared.emit_step(
                            "thinking",
                            label,
                            Some(detail.to_string()),
                            Some(total),
                            Some(elapsed),
                        );
                    });
                }
                AgentStreamEvent::Content(delta) => {
                    content_buf.push_str(delta);
                    // 收尾叙述节流外发：80 字或 150ms（与思考同参数）。
                    if content_buf.chars().count() >= 80
                        || narration_last_emit.elapsed() >= Duration::from_millis(150)
                    {
                        narration_last_emit = Instant::now();
                        shared_for_events.emit_step(
                            "narration",
                            "Agent",
                            Some(content_buf.clone()),
                            None,
                            None,
                        );
                    }
                }
                AgentStreamEvent::ToolCallDelta { .. } => {}
                AgentStreamEvent::ToolCall { name, input } => {
                    // 轮边界：思考窗口与活性计数重置（新一轮从零累计）。
                    thinking.reset();
                    let label = super::tool_step_label(name, input);
                    let beat = shared_for_events.beat();
                    if let Err(error) = shared_for_events.append_step(&label, beat) {
                        tracing::warn!(error = %error, "agentStep 日志写入失败");
                    }
                }
                AgentStreamEvent::ToolResult { name, summary, is_error } => {
                    if is_error {
                        let label = format!(
                            "{} 失败：{}",
                            name,
                            crate::agent::clip_chars(summary, 80)
                        );
                        let beat = shared_for_events.beat();
                        if let Err(error) = shared_for_events.append_step(&label, beat) {
                            tracing::warn!(error = %error, "agentStep 日志写入失败");
                        }
                    }
                }
            }
        })?;

        // 回合收尾：存消息历史 + 收尾叙述日志。
        {
            let mut record = shared.record.lock().unwrap();
            record.agent_messages = serde_json::to_string(&outcome.messages)
                .unwrap_or_else(|_| record.agent_messages.clone());
        }
        if !content_buf.trim().is_empty() {
            let label = format!(
                "Agent：{}",
                crate::agent::clip_chars(content_buf.trim(), 100)
            );
            let beat = shared.beat();
            shared.append_step(&label, beat)?;
        }
        shared.persist()?;
        tracing::info!(
            run_id = %run_id,
            turn = turns,
            steps = outcome.steps,
            exhausted = outcome.exhausted,
            "Agent 回合结束"
        );

        // 决定是否继续下一回合。
        let progressed = {
            let record = shared.record.lock().unwrap();
            baseline
                != (
                    record.log.len(),
                    record.beat_index,
                    record.state.clone(),
                    record.agent_messages.len(),
                )
        };
        let next = {
            let record = shared.record.lock().unwrap();
            let snapshot = CardSnapshot::parse(&record.card_snapshot);
            agent_tools::plan_turn(&record, tier, &snapshot)
        };
        match next {
            agent_tools::TurnKind::Stop => {
                let record = shared.record.lock().unwrap();
                break Ok(to_dto(&record));
            }
            _ if !progressed => {
                tracing::warn!(run_id = %run_id, "回合没有实质进展，停止推进（可用恢复继续）");
                let record = shared.record.lock().unwrap();
                break Ok(to_dto(&record));
            }
            _ => continue,
        }
    }
}

// ---------- 状态变更命令 ----------

/// 命令的返回：run 必带；chapter_content 仅在 resolve_capped(accept) 刚入稿时携带。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProseCommandOutcome {
    pub run: ProseRunDto,
    pub chapter_content: Option<String>,
}

impl ProseCommandOutcome {
    fn run_only(run: ProseRunDto) -> Self {
        Self {
            run,
            chapter_content: None,
        }
    }
}

impl AppContext {
    pub fn get_prose_run(&self, run_id: &str) -> AppResult<ProseRunDto> {
        let record = self
            .store
            .with_conn(|conn| prose_run::find_prose_run(conn, run_id))?
            .ok_or_else(|| AppError::NotFound(format!("流水线运行 {run_id}")))?;
        Ok(to_dto(&record))
    }

    /// 本章全部运行，按创建时间升序。
    pub fn list_prose_runs(&self, chapter_id: &str) -> AppResult<Vec<ProseRunDto>> {
        let rows = self
            .store
            .with_conn(|conn| prose_run::list_prose_runs(conn, chapter_id))?;
        Ok(rows.iter().map(to_dto).collect())
    }

    /// 取消运行：终态直接返回；否则改 Blocked、追加 blocked 日志，
    /// 并对已在推进的后台任务置取消标记。
    pub fn cancel_prose_run(&self, run_id: &str) -> AppResult<ProseRunDto> {
        let mut record = self
            .store
            .with_conn(|conn| prose_run::find_prose_run(conn, run_id))?
            .ok_or_else(|| AppError::NotFound(format!("流水线运行 {run_id}")))?;
        let state = RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard);
        if is_terminal(state) {
            return Ok(to_dto(&record));
        }
        record.state = RunState::Blocked.as_str().to_string();
        let beat = beat_of(&record);
        append_log(&mut record, "blocked", beat, json!({ "reason": "用户取消" }));
        tracing::warn!(run_id = %record.id, beat, "流水线被用户取消");
        self.store
            .with_conn(|conn| prose_run::update_prose_run(conn, &record))?;
        let registry = self
            .cancellations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(token) = registry.get(run_id) {
            token.store(true, Ordering::Relaxed);
        }
        Ok(to_dto(&record))
    }

    /// 启动一次运行（不推进；推进由 Tauri 层的 spawn_prose_advance 发起）。
    /// ADR 0008：卡上没有节拍时不再内联补卡（阻塞 LLM 调用无反馈、校验
    /// 失败直接落到作者脸上），置 FillingCard 由第一回合的编排 Agent 补卡，
    /// 校验报错自纠。
    #[allow(clippy::too_many_arguments)]
    pub fn start_prose_run(
        &self,
        book_id: &str,
        chapter_id: &str,
        tier: Tier,
        sample: Option<String>,
        intent: Option<String>,
        chapter_content: Option<String>,
    ) -> AppResult<ProseRunDto> {
        // 1. 章节必须属于这本书。
        self.store
            .with_conn(|conn| super::codex::chapter_order_in_book(conn, book_id, chapter_id))?;
        // 2. 前端未落库的草稿先落库。
        if let Some(content) = chapter_content {
            self.store.with_conn(|conn| {
                chapter::update(
                    conn,
                    chapter_id,
                    Some(&content),
                    Some(super::count_words(&content)),
                    None,
                    None,
                    &now_iso(),
                )
            })?;
        }
        // 3. 本章已有未到终态的运行时拒绝。
        let open = self
            .store
            .with_conn(|conn| prose_run::list_open_prose_runs(conn, chapter_id))?;
        if !open.is_empty() {
            return Err(AppError::Validation("本章已有进行中的写作".to_string()));
        }
        // 4. 日常档的打样必须非空。
        let sample = sample.map(|text| text.trim().to_string());
        if tier == Tier::Daily && sample.as_deref().unwrap_or("").is_empty() {
            return Err(AppError::Validation("日常档需要提供一段打样".to_string()));
        }
        // 5. 生成卡快照并插入运行记录。intent 记进快照 note：有卡时是作者
        //    补充，没卡时进第一回合的补卡提示。
        let note = intent
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_string();
        let snapshot =
            self.store
                .with_conn(|conn| context::snapshot_card(conn, chapter_id, &note))?;
        let state = if snapshot.beats.is_empty() {
            RunState::FillingCard.as_str().to_string()
        } else {
            RunState::Choosing.as_str().to_string()
        };
        let now = now_iso();
        let record = ProseRunRecord {
            id: uuid::Uuid::new_v4().to_string(),
            book_id: book_id.to_string(),
            chapter_id: chapter_id.to_string(),
            tier: tier.as_str().to_string(),
            state: state.to_string(),
            beat_index: 0,
            card_snapshot: snapshot.to_json(),
            sample_text: if tier == Tier::Daily { sample } else { None },
            last_inserted_text: None,
            log: "[]".to_string(),
            agent_messages: "[]".to_string(),
            created_at: now.clone(),
            updated_at: now,
        };
        self.store
            .with_conn(|conn| prose_run::insert_prose_run(conn, &record))?;
        tracing::info!(
            run_id = %record.id,
            tier = %record.tier,
            chapter_id = %record.chapter_id,
            beats = CardSnapshot::parse(&record.card_snapshot).beats.len(),
            state = %record.state,
            "流水线运行已创建"
        );
        // 6. 推进由调用方发起。
        Ok(to_dto(&record))
    }

    /// 作者在作战图面板确认当前卡：重取快照、记 confirmedCard、进入选梗概。
    pub fn confirm_prose_card(&self, run_id: &str) -> AppResult<ProseCommandOutcome> {
        if !self.prose_try_acquire(run_id) {
            return Err(AppError::Validation("该运行正在推进中".to_string()));
        }
        let result = self.confirm_prose_card_inner(run_id);
        self.prose_release(run_id);
        result
    }

    fn confirm_prose_card_inner(&self, run_id: &str) -> AppResult<ProseCommandOutcome> {
        let mut record = self
            .store
            .with_conn(|conn| prose_run::find_prose_run(conn, run_id))?
            .ok_or_else(|| AppError::NotFound(format!("流水线运行 {run_id}")))?;
        if RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard) != RunState::AwaitingCard
        {
            return Err(AppError::Validation("该运行不在等待确认的状态".to_string()));
        }
        let note = CardSnapshot::parse(&record.card_snapshot).note;
        let snapshot =
            self.store
                .with_conn(|conn| context::snapshot_card(conn, &record.chapter_id, &note))?;
        record.card_snapshot = snapshot.to_json();
        append_log(&mut record, "choice", 0, json!({ "confirmedCard": true }));
        record.state = RunState::Choosing.as_str().to_string();
        self.store
            .with_conn(|conn| prose_run::update_prose_run(conn, &record))?;
        Ok(ProseCommandOutcome::run_only(to_dto(&record)))
    }

    /// 作者选梗概（全托档拒绝：它的选择由编排 Agent 做出）。
    pub fn choose_outline(
        &self,
        run_id: &str,
        option_id: &str,
        supplement: Option<String>,
    ) -> AppResult<ProseCommandOutcome> {
        if !self.prose_try_acquire(run_id) {
            return Err(AppError::Validation("该运行正在推进中".to_string()));
        }
        let result = self.choose_outline_inner(run_id, option_id, supplement);
        self.prose_release(run_id);
        result
    }

    fn choose_outline_inner(
        &self,
        run_id: &str,
        option_id: &str,
        supplement: Option<String>,
    ) -> AppResult<ProseCommandOutcome> {
        let mut record = self
            .store
            .with_conn(|conn| prose_run::find_prose_run(conn, run_id))?
            .ok_or_else(|| AppError::NotFound(format!("流水线运行 {run_id}")))?;
        let tier = Tier::parse(&record.tier).unwrap_or(Tier::Daily);
        let state = RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard);
        if state != RunState::Choosing {
            return Err(AppError::Validation("该运行不在选梗概的状态".to_string()));
        }
        if tier == Tier::Auto {
            return Err(AppError::Validation("全托档的梗概由模型自选".to_string()));
        }
        let beat = beat_of(&record);
        let outlines = last_entry(&record, "outlines", beat)
            .ok_or_else(|| AppError::Validation("该拍还没有梗概".to_string()))?;
        let options = options_of(&outlines);
        let option = options
            .iter()
            .find(|item| item.id == option_id)
            .ok_or_else(|| AppError::Validation("所选梗概不在该拍的梗概列表里".to_string()))?
            .clone();
        let supplement = supplement
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty());
        append_log(
            &mut record,
            "choice",
            beat,
            json!({
                "optionId": option.id,
                "summary": option.summary,
                "offPlan": option.off_plan,
                "by": "user",
                "supplement": supplement,
            }),
        );
        record.state = RunState::Writing.as_str().to_string();
        self.store
            .with_conn(|conn| prose_run::update_prose_run(conn, &record))?;
        Ok(ProseCommandOutcome::run_only(to_dto(&record)))
    }

    /// 作者对修订封顶的稿子做裁决：accept 按入稿流程处理；revise 带意见重开一轮。
    pub fn resolve_capped(
        &self,
        run_id: &str,
        action: &str,
        feedback: Option<String>,
    ) -> AppResult<ProseCommandOutcome> {
        if !self.prose_try_acquire(run_id) {
            return Err(AppError::Validation("该运行正在推进中".to_string()));
        }
        let result = self.resolve_capped_inner(run_id, action, feedback);
        self.prose_release(run_id);
        result
    }

    fn resolve_capped_inner(
        &self,
        run_id: &str,
        action: &str,
        feedback: Option<String>,
    ) -> AppResult<ProseCommandOutcome> {
        let mut record = self
            .store
            .with_conn(|conn| prose_run::find_prose_run(conn, run_id))?
            .ok_or_else(|| AppError::NotFound(format!("流水线运行 {run_id}")))?;
        if RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard) != RunState::Capped {
            return Err(AppError::Validation("该运行不在修订封顶状态".to_string()));
        }
        match action {
            "accept" => {
                let issues = issues_of_review(&record, beat_of(&record));
                let mut content: Option<String> = None;
                land_beat(
                    self.store.as_ref(),
                    &mut record,
                    &mut |update| {
                        content = update.chapter_content.clone();
                    },
                    Some(issues),
                )?;
                Ok(ProseCommandOutcome {
                    run: to_dto(&record),
                    chapter_content: content,
                })
            }
            "revise" => {
                let feedback = feedback.unwrap_or_default();
                let beat = beat_of(&record);
                append_log(
                    &mut record,
                    "revise",
                    beat,
                    json!({ "reset": true, "feedback": feedback.trim() }),
                );
                record.state = RunState::Revising.as_str().to_string();
                self.store
                    .with_conn(|conn| prose_run::update_prose_run(conn, &record))?;
                Ok(ProseCommandOutcome::run_only(to_dto(&record)))
            }
            _ => Err(AppError::Validation(format!("未知的裁决动作：{action}"))),
        }
    }

    /// 恢复推进：Drafting / Reviewing / Revising 归一为 Writing 从当前拍
    /// 重新出文；FillingCard / Writing 直接继续（推进循环按状态出任务）。
    pub fn resume_prose_run(&self, run_id: &str) -> AppResult<ProseCommandOutcome> {
        if !self.prose_try_acquire(run_id) {
            return Err(AppError::Validation("该运行正在推进中".to_string()));
        }
        let result = self.resume_prose_run_inner(run_id);
        self.prose_release(run_id);
        result
    }

    fn resume_prose_run_inner(&self, run_id: &str) -> AppResult<ProseCommandOutcome> {
        let mut record = self
            .store
            .with_conn(|conn| prose_run::find_prose_run(conn, run_id))?
            .ok_or_else(|| AppError::NotFound(format!("流水线运行 {run_id}")))?;
        let state = RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard);
        if !matches!(
            state,
            RunState::Drafting
                | RunState::Reviewing
                | RunState::Revising
                | RunState::FillingCard
                | RunState::Writing
        ) {
            return Err(AppError::Validation("该运行不在可恢复的状态".to_string()));
        }
        if matches!(
            state,
            RunState::Drafting | RunState::Reviewing | RunState::Revising
        ) {
            record.state = RunState::Writing.as_str().to_string();
        }
        self.store
            .with_conn(|conn| prose_run::update_prose_run(conn, &record))?;
        Ok(ProseCommandOutcome::run_only(to_dto(&record)))
    }

    /// 原位重写（06）：对最近一拍提修改意见后新建一次运行，复用推进循环。
    /// 只针对日常档；入稿时由 land_beat 按来源段落做原位替换。
    pub fn revise_last_beat(
        &self,
        book_id: &str,
        chapter_id: &str,
        feedback: &str,
    ) -> AppResult<ProseCommandOutcome> {
        // 章节必须属于这本书。
        self.store
            .with_conn(|conn| super::codex::chapter_order_in_book(conn, book_id, chapter_id))?;
        let feedback = feedback.trim();
        if feedback.is_empty() {
            return Err(AppError::Validation("修改意见不能为空".to_string()));
        }
        // 本章最近一条日常档运行，必须有 last_inserted_text。
        let runs = self
            .store
            .with_conn(|conn| prose_run::list_prose_runs(conn, chapter_id))?;
        let original = runs
            .iter()
            .rev()
            .find(|run| run.tier == Tier::Daily.as_str())
            .ok_or_else(|| AppError::Validation("没有可以重写的段落".to_string()))?;
        let source_text = original
            .last_inserted_text
            .clone()
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
            .ok_or_else(|| AppError::Validation("没有可以重写的段落".to_string()))?;
        // 同一章同时只能有一个未结束的运行。
        let open = self
            .store
            .with_conn(|conn| prose_run::list_open_prose_runs(conn, chapter_id))?;
        if !open.is_empty() {
            return Err(AppError::Validation("本章已有进行中的写作".to_string()));
        }
        // 原段落必须逐字出现在正文里（手动改过就无法定位替换）。
        let touched = self.store.with_conn(|conn| {
            Ok(chapter::find(conn, chapter_id)?
                .map(|record| record.content.contains(&source_text))
                .unwrap_or(false))
        })?;
        if !touched {
            return Err(AppError::Validation(
                "这段文字已被手动修改，无法原位重写".to_string(),
            ));
        }
        // 新运行：沿用原运行的卡快照与拍序号；日志第一条 choice 记
        // reviseOfRunId 与反馈（梗概沿用原运行的选择，装配里仍有【所选梗概】）。
        let beat = beat_of(original);
        let previous_choice = last_entry(original, "choice", beat)
            .map(|entry| entry.payload)
            .unwrap_or(Value::Null);
        let first = LogEntry {
            seq: 1,
            kind: "choice".to_string(),
            beat,
            payload: json!({
                "reviseOfRunId": original.id,
                "feedback": feedback,
                "optionId": previous_choice.get("optionId"),
                "summary": previous_choice.get("summary"),
                "offPlan": previous_choice.get("offPlan"),
                "by": "user",
            }),
        };
        let now = now_iso();
        let record = ProseRunRecord {
            id: uuid::Uuid::new_v4().to_string(),
            book_id: book_id.to_string(),
            chapter_id: chapter_id.to_string(),
            tier: Tier::Daily.as_str().to_string(),
            state: RunState::Writing.as_str().to_string(),
            beat_index: original.beat_index,
            card_snapshot: original.card_snapshot.clone(),
            sample_text: None,
            last_inserted_text: None,
            log: serde_json::to_string(&vec![first]).unwrap_or_else(|_| "[]".to_string()),
            agent_messages: "[]".to_string(),
            created_at: now.clone(),
            updated_at: now,
        };
        self.store
            .with_conn(|conn| prose_run::insert_prose_run(conn, &record))?;
        tracing::info!(
            run_id = %record.id,
            source_run_id = %original.id,
            beat,
            "原位重写运行已创建"
        );
        Ok(ProseCommandOutcome::run_only(to_dto(&record)))
    }

    /// 回滚（06）：全托档回滚到某一拍重写。撤掉该拍及之后入稿的文本，
    /// 从该拍起重新编排（推进循环按 Choosing + 全托直接开写）。
    pub fn rollback_prose_run(&self, run_id: &str, to_beat: u64) -> AppResult<ProseCommandOutcome> {
        if !self.prose_try_acquire(run_id) {
            return Err(AppError::Validation("该运行正在推进中".to_string()));
        }
        let result = self.rollback_prose_run_inner(run_id, to_beat);
        self.prose_release(run_id);
        result
    }

    fn rollback_prose_run_inner(&self, run_id: &str, to_beat: u64) -> AppResult<ProseCommandOutcome> {
        let mut record = self
            .store
            .with_conn(|conn| prose_run::find_prose_run(conn, run_id))?
            .ok_or_else(|| AppError::NotFound(format!("流水线运行 {run_id}")))?;
        let tier = Tier::parse(&record.tier).unwrap_or(Tier::Daily);
        if tier != Tier::Auto {
            return Err(AppError::Validation("只有全托档支持回滚".to_string()));
        }
        let state = RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard);
        if !is_terminal(state) {
            return Err(AppError::Validation("该运行不在可回滚的状态".to_string()));
        }
        let total = CardSnapshot::parse(&record.card_snapshot).beats.len() as u64;
        if to_beat >= total {
            return Err(AppError::Validation("回滚目标超出本章节拍范围".to_string()));
        }
        // 该拍及之后的入稿文本按入稿规则拼起来，用于逐字比对正文末尾。
        let log = parse_log(&record.log);
        let removed: Vec<String> = log
            .iter()
            .filter(|entry| entry.kind == "landed" && entry.beat >= to_beat)
            .filter_map(|entry| {
                entry
                    .payload
                    .get("text")
                    .and_then(Value::as_str)
                    .map(|text| text.trim().to_string())
            })
            .filter(|text| !text.is_empty())
            .collect();
        let joined = removed.join("\n\n");
        let previous_text = log
            .iter()
            .rev()
            .find(|entry| entry.kind == "landed" && entry.beat < to_beat)
            .and_then(|entry| {
                entry
                    .payload
                    .get("text")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
        // 从 to_beat 起重新编排：该拍及之后的旧日志清掉，再追加 rollback。
        record.log = serde_json::to_string(
            &log.into_iter()
                .filter(|entry| entry.beat < to_beat)
                .collect::<Vec<_>>(),
        )
        .unwrap_or_else(|_| record.log.clone());
        append_log(&mut record, "rollback", to_beat, json!({ "toBeat": to_beat }));
        record.beat_index = to_beat as i64;
        record.state = RunState::Choosing.as_str().to_string();
        record.last_inserted_text = if to_beat == 0 { None } else { previous_text };
        // 截正文与更新运行记录放同一个事务：中断不会出现正文截了而运行没回滚。
        let new_content = self.store.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            let existing = chapter::find(&tx, &record.chapter_id)?
                .ok_or_else(|| AppError::NotFound(format!("章节 {}", record.chapter_id)))?;
            let mut content = existing.content;
            if !joined.is_empty() {
                if !content.ends_with(&joined) {
                    return Err(AppError::Validation(
                        "正文已被手动修改，无法回滚".to_string(),
                    ));
                }
                let mut prefix = content[..content.len() - joined.len()].to_string();
                while prefix.ends_with('\n') {
                    prefix.pop();
                }
                content = prefix;
            }
            chapter::set_content(&tx, &record.chapter_id, &content, &now_iso())?;
            prose_run::update_prose_run(&tx, &record)?;
            tx.commit()?;
            tracing::info!(run_id = %record.id, to_beat, "回滚完成，正文已截尾");
            Ok(content)
        })?;
        Ok(ProseCommandOutcome {
            run: to_dto(&record),
            chapter_content: Some(new_content),
        })
    }

    /// 推进一个运行（spawn_blocking 的目标）：解析两个槽位的网关、登记取消
    /// 令牌后转给纯函数形态的 advance_core。
    pub fn advance_prose_run(
        &self,
        run_id: &str,
        on_update: impl FnMut(ProseUpdate) + 'static,
        on_chunk: impl FnMut(u64, &str) + 'static,
        on_step: impl FnMut(ProseStep) + 'static,
    ) -> AppResult<ProseRunDto> {
        let (write_provider, write_model) = self.resolve_model_for_slot(ModelSlot::Write, None)?;
        let (discuss_provider, discuss_model) =
            self.resolve_model_for_slot(ModelSlot::Discuss, None)?;
        let gateways = PairedGateways {
            write: Arc::new(self.gateway_for(&write_provider)?),
            discuss: Arc::new(self.gateway_for(&discuss_provider)?),
            write_model: write_model.name.clone(),
            write_temperature: write_model.temperature,
            write_context_window: write_model.context_window,
            discuss_model: discuss_model.name.clone(),
            discuss_temperature: discuss_model.temperature,
            discuss_context_window: discuss_model.context_window,
        };
        let token = Arc::new(AtomicBool::new(false));
        {
            let mut registry = self
                .cancellations
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            registry.insert(run_id.to_string(), Arc::clone(&token));
        }
        let result = advance_core(
            Arc::clone(&self.store),
            &gateways,
            run_id,
            Some(token),
            on_update,
            on_chunk,
            on_step,
        );
        {
            let mut registry = self
                .cancellations
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            registry.remove(run_id);
        }
        result
    }
}
