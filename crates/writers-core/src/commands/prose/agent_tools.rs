//! 编排工具（ADR 0008）：写作模式的 Agent 编排工具——出文、产卡、发梗概，
//! 与只读检索工具并列装配。工具在 spawn_blocking 的同步上下文里执行，
//! 可以阻塞调 LLM。
//!
//! `SharedAdvance` 是推进循环与编排工具共享的运行上下文：整个推进发生在
//! spawn_blocking 的同一线程里（`AgentService::run_stream` 同步调用工具的
//! `call`），Arc/Mutex 只是满足 `AgentTool: Send + Sync` 约束的借用形态，
//! 不存在真实的跨线程并发访问，因此 `Send/Sync` 用 `unsafe impl` 提供。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::agent::AgentTool;
use crate::commands::codex::plan::generate_chapter_plan_with;
use crate::shared::dto::{RunState, Tier};
use crate::shared::error::{AppError, AppResult};
use crate::shared::events::{ProseStep, ProseUpdate};
use crate::store::prose_run::ProseRunRecord;
use crate::store::Store;

use super::context::{snapshot_card, CardSnapshot};
use super::outlines::OutlineOption;
use super::{
    advance_after_landing, append_log, assemble_draft_context, beat_of, draft_request,
    last_entry, land_beat, review_draft, revise_count, text_of_draft, ChunkThrottle,
    ThinkingStream, MAX_REVISION_ROUNDS,
};

// ---------- 共享上下文 ----------

/// 推进循环与编排工具共享的运行上下文（安全性说明见模块注释）。
pub(crate) struct SharedAdvance {
    pub store: Arc<Store>,
    pub gateways: Arc<super::SlotGateways>,
    /// 运行 id：瞬时步骤事件（prose://step）的载荷字段，避开 record 锁。
    pub run_id: String,
    /// 运行记录的唯一权威副本：推进循环与工具都读写它，每次状态变化后
    /// 调 `persist` / `persist_locked` 落库并广播。
    pub record: Mutex<ProseRunRecord>,
    pub on_update: Mutex<Box<dyn FnMut(ProseUpdate)>>,
    pub on_chunk: Mutex<Box<dyn FnMut(u64, &str)>>,
    pub on_step: Mutex<Box<dyn FnMut(ProseStep)>>,
    /// 取消令牌：None = 无取消通道（单测）。
    pub cancel: Option<Arc<AtomicBool>>,
    pub tier: Tier,
}

// 执行全程在同一线程（见模块注释），Send/Sync 仅为满足工具 trait 约束。
unsafe impl Send for SharedAdvance {}
unsafe impl Sync for SharedAdvance {}

impl SharedAdvance {
    pub fn is_cancelled(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }

    pub fn beat(&self) -> u64 {
        beat_of(&self.record.lock().unwrap())
    }

    /// 落库并广播（调用方不持有 record 锁时使用）。
    pub fn persist(&self) -> AppResult<()> {
        let record = self.record.lock().unwrap();
        self.persist_locked(&record)
    }

    /// 落库并广播（调用方已持有 record 锁；借用 Guard 内部的记录）。
    pub fn persist_locked(&self, record: &ProseRunRecord) -> AppResult<()> {
        let mut on_update = self.on_update.lock().unwrap();
        super::persist_with_chapter(&self.store, record, &mut **on_update, None)
    }

    /// 追加一条 agentStep 日志并落库广播。
    pub fn append_step(&self, label: &str, beat: u64) -> AppResult<()> {
        let mut record = self.record.lock().unwrap();
        append_log(&mut record, "agentStep", beat, json!({ "label": label }));
        self.persist_locked(&record)
    }

    /// 外发一次出文增量。
    pub fn emit_chunk(&self, beat: u64, delta: &str) {
        let mut on_chunk = self.on_chunk.lock().unwrap();
        on_chunk(beat, delta);
    }

    /// 外发一条瞬时过程事件（思考 / 补卡产出 / 收尾叙述），不落库。
    pub fn emit_step(
        &self,
        kind: &str,
        label: &str,
        detail: Option<String>,
        thinking_total_chars: Option<u64>,
        thinking_elapsed_ms: Option<u64>,
    ) {
        let mut on_step = self.on_step.lock().unwrap();
        on_step(ProseStep {
            run_id: self.run_id.clone(),
            kind: kind.to_string(),
            label: label.to_string(),
            detail,
            thinking_total_chars,
            thinking_elapsed_ms,
        });
    }

    /// 把一次思考增量经滑动窗口节流后以 prose://step 外发。
    pub fn emit_thinking(&self, stream: &mut super::ThinkingStream, delta: &str) {
        let shared = self;
        stream.push(delta, &mut |label, detail, total, elapsed| {
            shared.emit_step("thinking", label, Some(detail.to_string()), Some(total), Some(elapsed));
        });
    }
}

// ---------- 回合任务 ----------

/// 一个 turn 的任务类型；提示词由推进循环按档位与状态拼装。
pub(crate) enum TurnKind {
    /// 等作者或终态：结束推进。
    Stop,
    /// 补卡。
    FillCard,
    /// 发梗概给作者选。
    OfferOutlines,
    /// 写当前拍；`recovery` 是封顶重开（resolve_capped(revise)）时的作者意见。
    WriteBeat { recovery: Option<String> },
}

/// 按运行状态与档位决定下一个 turn 的任务。
/// 前置条件：调用方已把 Drafting/Reviewing/Revising 归一为 Writing、
/// 全托档的 Choosing 归一为 Writing。
pub(crate) fn plan_turn(record: &ProseRunRecord, tier: Tier, snapshot: &CardSnapshot) -> TurnKind {
    let state = RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard);
    match state {
        RunState::Finished
        | RunState::Blocked
        | RunState::Capped
        | RunState::AwaitingCard
        | RunState::Landed => TurnKind::Stop,
        RunState::FillingCard => TurnKind::FillCard,
        RunState::Choosing => {
            if snapshot.beats.is_empty() {
                return TurnKind::FillCard;
            }
            let beat = beat_of(record);
            // 日常、偷懒档已发过梗概就停，等作者选；否则先发梗概。
            if tier != Tier::Auto && last_entry(record, "outlines", beat).is_some() {
                TurnKind::Stop
            } else if tier == Tier::Auto {
                TurnKind::WriteBeat { recovery: None }
            } else {
                TurnKind::OfferOutlines
            }
        }
        RunState::Writing => {
            let beat = beat_of(record);
            // 封顶重开：最近一条 reset 的 revise 带作者意见。
            let recovery = last_entry(record, "revise", beat)
                .filter(|entry| {
                    entry
                        .payload
                        .get("reset")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                })
                .and_then(|entry| {
                    entry
                        .payload
                        .get("feedback")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .filter(|text| !text.trim().is_empty());
            TurnKind::WriteBeat { recovery }
        }
        // 旧状态不应到达（调用方已归一）；兜底按停处理。
        RunState::Drafting | RunState::Reviewing | RunState::Revising => TurnKind::Stop,
    }
}

// ---------- write_beat ----------

/// 出文工具：写出当前节拍的正文，内部完成审核与入稿（0007 §6/§8 不变）。
/// 修订循环（最多 2 轮重写）在工具内部完成；封顶时按档位处理。
pub(crate) struct WriteBeatTool {
    shared: Arc<SharedAdvance>,
}

impl WriteBeatTool {
    pub(crate) fn new(shared: Arc<SharedAdvance>) -> Self {
        Self { shared }
    }

    /// Write 槽位流式出文（增量经 ChunkThrottle 外发），思考增量同样经
    /// prose://step 外发（写作模型是推理模型时出文前的静默不再盲等），
    /// 并把草稿记入日志。
    fn write_stream(&self, beat: u64, user: String) -> AppResult<String> {
        let gateways = &self.shared.gateways;
        let request = draft_request(&gateways.write_model, gateways.write_temperature, user);
        let mut throttle = ChunkThrottle::new();
        let mut thinking = ThinkingStream::new("写作思考");
        let shared = Arc::clone(&self.shared);
        let response = gateways.write.chat_stream(
            request,
            &mut |delta| {
                throttle.push(delta, beat, &mut |beat, delta| shared.emit_chunk(beat, delta));
                true
            },
            &mut |reasoning| shared.emit_thinking(&mut thinking, reasoning),
            &mut |_, _, _| {},
        )?;
        throttle.flush(beat, &mut |beat, delta| shared.emit_chunk(beat, delta));
        let mut record = self.shared.record.lock().unwrap();
        append_log(&mut record, "draft", beat, json!({ "text": response.content }));
        self.shared.persist_locked(&record)?;
        Ok(response.content)
    }

    /// 修订重写的用户消息：同一份装配结果 + 上一稿 + 审核意见（0007 §6）。
    fn revise_user(&self, snapshot: &CardSnapshot, beat: u64, issues: &[super::ReviewIssue]) -> AppResult<String> {
        let shared = &self.shared;
        let record = shared.record.lock().unwrap();
        let choice = last_entry(&record, "choice", beat)
            .map(|entry| entry.payload)
            .unwrap_or(Value::Null);
        let original = text_of_draft(&record, beat);
        let mut user = shared.store.with_conn(|conn| {
            super::context::assemble_beat_context(
                conn,
                &record.book_id,
                &record.chapter_id,
                snapshot,
                beat as usize,
                None,
                &choice,
                None,
            )
        })?;
        user.push_str(&format!("【上一稿】\n{original}\n"));
        if !issues.is_empty() {
            user.push_str("【审核意见】\n");
            for (index, issue) in issues.iter().enumerate() {
                user.push_str(&format!(
                    "{}. 「{}」{}。建议：{}\n",
                    index + 1,
                    issue.quote,
                    issue.reason,
                    issue.suggestion
                ));
            }
        }
        user.push_str("根据以上审核意见重写，只输出重写后的完整正文。\n");
        Ok(user)
    }
}

impl AgentTool for WriteBeatTool {
    fn name(&self) -> &str {
        "write_beat"
    }

    fn description(&self) -> &str {
        "写出当前节拍的正文并完成审核与入稿。参数 notes 是给写手的补充要点（可选）：\
本拍的走向要点、写手需要注意的点。审核通过会自动入稿并推进到下一拍；\
修订封顶时日常/偷懒档停下等作者裁决，全托档照样入稿。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "notes": {"type": "string", "description": "给写手的补充要点：本拍走向、需要注意的点"}
            }
        })
    }

    /// 日常/偷懒档写完一拍本回合结束；全托档连续写多拍。
    fn is_final(&self) -> bool {
        self.shared.tier != Tier::Auto
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let shared = &self.shared;
        if shared.is_cancelled() {
            return Err(AppError::Validation("运行已取消".to_string()));
        }
        let value = serde_json::from_str::<Value>(input.trim())
            .map_err(|_| AppError::Validation("工具入参需要是 JSON 对象".to_string()))?;
        let notes = value
            .get("notes")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_string();

        let (beat, snapshot) = {
            let record = shared.record.lock().unwrap();
            let state = RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard);
            if state != RunState::Writing {
                return Err(AppError::Validation(format!(
                    "当前状态是 {}，不是 writing，无法写出本拍",
                    state.as_str()
                )));
            }
            let snapshot = CardSnapshot::parse(&record.card_snapshot);
            let beat = beat_of(&record);
            if snapshot.beats.is_empty() {
                return Err(AppError::Validation(
                    "作战卡还没有节拍，请先调用 generate_card 补卡".to_string(),
                ));
            }
            if beat as usize >= snapshot.beats.len() {
                return Err(AppError::Validation("所有节拍已经写完".to_string()));
            }
            (beat, snapshot)
        };

        // 全托自定走向：该拍还没有 choice 日志时先补一条（summary 取 notes
        // 或本拍目标），保证事后可追溯（0007 决策日志口径）。
        {
            let mut record = shared.record.lock().unwrap();
            if last_entry(&record, "choice", beat).is_none() {
                let goal = snapshot.beats[beat as usize].goal.trim().to_string();
                let summary = if notes.is_empty() { goal } else { notes.clone() };
                append_log(
                    &mut record,
                    "choice",
                    beat,
                    json!({ "summary": summary, "by": "agent" }),
                );
                shared.persist_locked(&record)?;
            }
        }

        // 装配 11 块上下文 + 写手备注；本运行第一次出文把用户消息全量打印
        // 到日志（07 验收口径：人工核对打样与禁用句式确实进入提示词）。
        let user = {
            let record = shared.record.lock().unwrap();
            let drafted_before = serde_json::from_str::<Vec<Value>>(&record.log)
                .unwrap_or_default()
                .iter()
                .any(|entry| entry["kind"] == "draft");
            let mut user = assemble_draft_context(&shared.store, &record, &snapshot, beat)?;
            if !notes.is_empty() {
                user.push_str(&format!("【写手备注】{notes}\n"));
            }
            if drafted_before {
                tracing::info!(
                    run_id = %record.id,
                    beat,
                    chars = user.chars().count(),
                    "出文请求装配完成"
                );
            } else {
                tracing::info!(
                    run_id = %record.id,
                    beat,
                    user = %user,
                    "出文请求的用户消息"
                );
            }
            user
        };
        self.write_stream(beat, user)?;

        // 写作 + 审核 + 修订循环（0007 §6：修订封顶 2 轮）。
        loop {
            let mut review_thinking = ThinkingStream::new("审核思考");
            let shared_for_review = Arc::clone(&shared);
            let (issues, code_issues, dropped) = {
                let record = shared.record.lock().unwrap();
                review_draft(
                    &shared.store,
                    &shared.gateways,
                    &record,
                    &snapshot,
                    beat,
                    &mut |reasoning| {
                        shared_for_review.emit_thinking(&mut review_thinking, reasoning)
                    },
                )?
            };
            {
                let mut record = shared.record.lock().unwrap();
                append_log(
                    &mut record,
                    "review",
                    beat,
                    json!({
                        "verdict": if issues.is_empty() { "pass" } else { "fail" },
                        "issues": serde_json::to_value(&issues).unwrap_or(Value::Null),
                        "codeIssues": serde_json::to_value(&code_issues).unwrap_or(Value::Null),
                        "dropped": dropped,
                    }),
                );
                shared.persist_locked(&record)?;
            }
            let revise_rounds = {
                let record = shared.record.lock().unwrap();
                revise_count(&record, beat)
            };
            if issues.is_empty() {
                // 审核通过 → 入稿（0007 §8）。
                let mut record = shared.record.lock().unwrap();
                {
                    let mut on_update = shared.on_update.lock().unwrap();
                    land_beat(&shared.store, &mut record, &mut **on_update, None)?;
                }
                advance_after_landing(&mut record, shared.tier);
                shared.persist_locked(&record)?;
                return Ok(json!({
                    "landed": true,
                    "beat": beat + 1,
                    "reviewSummary": "审核通过，已入稿",
                })
                .to_string());
            }
            if revise_rounds >= MAX_REVISION_ROUNDS {
                if shared.tier == Tier::Auto {
                    // 全托照样入稿，landed 上带审核未通过与问题清单（0007 §7）。
                    let mut record = shared.record.lock().unwrap();
                    {
                        let mut on_update = shared.on_update.lock().unwrap();
                        land_beat(
                            &shared.store,
                            &mut record,
                            &mut **on_update,
                            Some(issues.clone()),
                        )?;
                    }
                    advance_after_landing(&mut record, shared.tier);
                    shared.persist_locked(&record)?;
                    return Ok(json!({
                        "landed": true,
                        "beat": beat + 1,
                        "passedReview": false,
                        "issues": serde_json::to_value(&issues).unwrap_or(Value::Null),
                        "reviewSummary": "修订封顶，按全托规则入稿（未通过审核）",
                    })
                    .to_string());
                }
                // 日常、偷懒档停在 capped，等作者裁决。
                let mut record = shared.record.lock().unwrap();
                record.state = RunState::Capped.as_str().to_string();
                shared.persist_locked(&record)?;
                return Ok(json!({
                    "capped": true,
                    "issues": serde_json::to_value(&issues).unwrap_or(Value::Null),
                })
                .to_string());
            }
            // 修订重写：记 revise 日志（计数 +1），带上一稿与审核意见重写。
            let user = self.revise_user(&snapshot, beat, &issues)?;
            {
                let mut record = shared.record.lock().unwrap();
                append_log(
                    &mut record,
                    "revise",
                    beat,
                    json!({ "issues": serde_json::to_value(&issues).unwrap_or(Value::Null) }),
                );
                shared.persist_locked(&record)?;
            }
            self.write_stream(beat, user)?;
        }
    }
}

// ---------- offer_outlines ----------

/// 梗概工具：日常与偷懒档每拍开始时由 Agent 调用，把 3~5 个梗概写进
/// 运行日志并渲染成过程卡按钮；调用即结束本回合等作者选。
/// 全托档不使用（走向由 Agent 在 write_beat 的 notes 里自定）。
pub(crate) struct OfferOutlinesTool {
    shared: Arc<SharedAdvance>,
}

impl OfferOutlinesTool {
    pub(crate) fn new(shared: Arc<SharedAdvance>) -> Self {
        Self { shared }
    }
}

/// 梗概数量的合法下限与上限（与 outlines 模块的口径一致）。
const MIN_OUTLINES: usize = 3;
const MAX_OUTLINES: usize = 5;

impl AgentTool for OfferOutlinesTool {
    fn name(&self) -> &str {
        "offer_outlines"
    }

    fn description(&self) -> &str {
        "为当前节拍提供 3 到 5 个剧情走向梗概给作者选择。调用后本回合结束，等待作者选择。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "options": {
                    "type": "array",
                    "minItems": 3,
                    "maxItems": 5,
                    "items": {
                        "type": "object",
                        "properties": {
                            "summary": {"type": "string", "description": "梗概，一两句话"},
                            "offPlan": {"type": "boolean", "description": "是否偏离作战卡，默认 false"}
                        },
                        "required": ["summary"]
                    },
                    "description": "梗概选项数组，3 到 5 个"
                }
            },
            "required": ["options"]
        })
    }

    /// 调用即结束本回合。
    fn is_final(&self) -> bool {
        true
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let shared = &self.shared;
        let value = serde_json::from_str::<Value>(input.trim())
            .map_err(|_| AppError::Validation("工具入参需要是 JSON 对象".to_string()))?;
        let raw = value
            .get("options")
            .and_then(Value::as_array)
            .ok_or_else(|| AppError::Validation("缺少 options 数组".to_string()))?;
        if raw.len() < MIN_OUTLINES || raw.len() > MAX_OUTLINES {
            return Err(AppError::Validation(format!(
                "梗概数量必须是 {MIN_OUTLINES} 到 {MAX_OUTLINES} 个，当前 {} 个",
                raw.len()
            )));
        }
        let mut options = Vec::with_capacity(raw.len());
        for (index, item) in raw.iter().enumerate() {
            let summary = item
                .get("summary")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .ok_or_else(|| AppError::Validation(format!("第 {} 个梗概缺少 summary", index + 1)))?
                .to_string();
            options.push(OutlineOption {
                id: format!("o{}", index + 1),
                summary,
                off_plan: item
                    .get("offPlan")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
        let count = options.len();
        let mut record = shared.record.lock().unwrap();
        let state = RunState::parse(&record.state).unwrap_or(RunState::AwaitingCard);
        if state != RunState::Choosing {
            return Err(AppError::Validation(format!(
                "当前状态是 {}，不是 choosing，不需要提供梗概",
                state.as_str()
            )));
        }
        if shared.tier == Tier::Auto {
            return Err(AppError::Validation(
                "全托档不提供梗概选项，走向由你在 write_beat 的 notes 里自定".to_string(),
            ));
        }
        let beat = beat_of(&record);
        append_log(
            &mut record,
            "outlines",
            beat,
            json!({ "options": serde_json::to_value(&options).unwrap_or(Value::Null) }),
        );
        shared.persist_locked(&record)?;
        Ok(json!({
            "offered": true,
            "count": count,
            "message": "梗概已交给作者选择，本回合结束。",
        })
        .to_string())
    }
}

// ---------- generate_card ----------

/// 补卡工具：为本章生成作战卡（章级计划 + 节拍 + 禁令）。内部调
/// `generate_chapter_plan_with`（与作战图入口同一实现）；校验失败
/// （禁令超过 50 字、实体名对不上等）以 Err 返回，Agent 换写法重试。
pub(crate) struct GenerateCardTool {
    shared: Arc<SharedAdvance>,
}

impl GenerateCardTool {
    pub(crate) fn new(shared: Arc<SharedAdvance>) -> Self {
        Self { shared }
    }
}

impl AgentTool for GenerateCardTool {
    fn name(&self) -> &str {
        "generate_card"
    }

    fn description(&self) -> &str {
        "为本章生成作战卡（本章目标、出场人物、节拍、禁令）。\
参数 intent 是作者的写作意向（可选）。\
生成结果违反校验（如某条禁令超过 50 字）时会返回错误原因，请按错误原因调整后重试。"
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "intent": {"type": "string", "description": "作者的写作意向，可选"}
            }
        })
    }

    /// 日常/偷懒档补卡后本回合结束（推进包装器接着决定发梗概）；全托档
    /// 补卡成功后在同一回合继续 write_beat。
    fn is_final(&self) -> bool {
        self.shared.tier != Tier::Auto
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let shared = &self.shared;
        let value = serde_json::from_str::<Value>(input.trim()).unwrap_or(Value::Null);
        let intent = value
            .get("intent")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        let (book_id, chapter_id, note) = {
            let record = shared.record.lock().unwrap();
            (
                record.book_id.clone(),
                record.chapter_id.clone(),
                CardSnapshot::parse(&record.card_snapshot).note,
            )
        };
        let gateways = &shared.gateways;
        // 补卡全程流式外发：思考增量走「补卡思考」，正文增量（计划 JSON）
        // 节流后走「正在生成作战卡」——补卡可长数分钟，界面不再静默盲等。
        let mut plan_thinking = ThinkingStream::new("补卡思考");
        let mut plan_buf = String::new();
        let mut plan_throttle = ChunkThrottle::new();
        let shared_for_plan = Arc::clone(&shared);
        let hooks = super::super::codex::plan::PlanStreamHooks {
            on_reasoning: &mut |reasoning| {
                shared_for_plan.emit_thinking(&mut plan_thinking, reasoning)
            },
            on_delta: &mut |delta| {
                plan_buf.push_str(delta);
                plan_throttle.push(
                    delta,
                    0,
                    &mut |_beat, _delta| {
                        shared_for_plan.emit_step(
                            "card",
                            "正在生成作战卡",
                            Some(plan_buf.clone()),
                            None,
                            None,
                        )
                    },
                );
            },
        };
        // 校验失败以 Err 返回给 Agent 自纠重试（错误消息回灌，作者看不到）。
        let dto = generate_chapter_plan_with(
            &shared.store,
            gateways.discuss.as_ref(),
            &gateways.discuss_model,
            gateways.discuss_temperature,
            &book_id,
            &chapter_id,
            intent.or_else(|| {
                let note = note.trim();
                (!note.is_empty()).then(|| note.to_string())
            }),
            Some(hooks),
        )?;
        // 以新卡重取快照，冲突数决定是否停在等确认（0007 §2）。
        let snapshot =
            shared
                .store
                .with_conn(|conn| snapshot_card(conn, &chapter_id, &note))?;
        if snapshot.beats.is_empty() {
            return Err(AppError::Validation(
                "生成的作战卡没有节拍：beats 数组要有 3 到 6 个节拍，请重试".to_string(),
            ));
        }
        let conflicts: Vec<Value> = serde_json::from_str(&dto.conflicts).unwrap_or_default();
        let conflict_count = conflicts.len();
        let mut record = shared.record.lock().unwrap();
        record.card_snapshot = snapshot.to_json();
        record.state = if conflict_count > 0 && shared.tier != Tier::Auto {
            RunState::AwaitingCard.as_str().to_string()
        } else if shared.tier == Tier::Auto {
            RunState::Writing.as_str().to_string()
        } else {
            RunState::Choosing.as_str().to_string()
        };
        shared.persist_locked(&record)?;
        tracing::info!(
            run_id = %record.id,
            beats = snapshot.beats.len(),
            conflicts = conflict_count,
            state = %record.state,
            "补卡完成"
        );
        let message = if conflict_count > 0 && shared.tier != Tier::Auto {
            "作战卡已生成但有冲突，已停下等待作者在作战图面板确认。本回合结束。"
        } else {
            "作战卡已生成。"
        };
        Ok(json!({
            "generated": true,
            "beats": snapshot.beats.len(),
            "conflicts": conflict_count,
            "message": message,
        })
        .to_string())
    }
}
