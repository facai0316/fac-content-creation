//! 批次 06 验收：原位重写、回滚与恢复事务，全部用假网关跑通。
//!
//! 原位重写复用推进循环（ADR 0008）：新建一条日常档运行，日志第一条
//! choice 带 reviseOfRunId，入稿时按来源段落做原位替换。回滚只针对全托
//! 档终态，按正文末尾逐字比对撤掉 to_beat 起的入稿文本。
//! 脚本回复顺序与新回合序列对齐：chat_stream 带工具 = 编排 Agent 的工具
//! 调用轮；不带工具 = Write 槽位出文；chat() = 审核 JSON。

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde_json::json;
use writers_core::commands::prose::{self, ProseGateways, RunState, Tier};
use writers_core::commands::AppContext;
use writers_core::llm::{ChatRequest, ChatResponse, ModelGateway, ToolCallOut};
use writers_core::shared::dto::{BookInput, CodexEntityInput, RemoteModelDto};
use writers_core::shared::error::{AppError, AppResult};
use writers_core::store::prose_run::ProseRunRecord;
use writers_core::store::{chapter, codex, prose_run};
use writers_core::shared::now_iso;

fn ctx_in_memory() -> AppContext {
    AppContext::from_parts(
        writers_core::store::Store::open_in_memory().expect("内存库初始化"),
        Arc::new(writers_core::llm::secrets::MemorySecretStore::default()),
        std::env::temp_dir(),
    )
}

/// 建书（自带第 1 章），返回 (ctx, book_id, chapter_id)。
fn fixture() -> (AppContext, String, String) {
    let ctx = ctx_in_memory();
    let book = ctx
        .create_book(BookInput {
            id: None,
            title: "长夜将明".to_string(),
            subtitle: None,
            synopsis: None,
        })
        .expect("建书");
    let chapter = ctx
        .chapters(&book.id)
        .expect("列章")
        .into_iter()
        .next()
        .expect("第 1 章");
    (ctx, book.id, chapter.id)
}

/// 建两个实体：沈砚与阿七（阿七不在出场人物里，用来触发出场人越界）。
fn setup_entities(ctx: &AppContext, book_id: &str) {
    for (name, summary) in [
        ("沈砚", "追查青铜钥匙的主角"),
        ("阿七", "暗巷里的线人"),
    ] {
        ctx.save_codex_entity(
            book_id,
            CodexEntityInput {
                id: None,
                category: "character".to_string(),
                name: name.to_string(),
                aliases: vec![],
                summary: Some(summary.to_string()),
                status: None,
                is_pinned: false,
                bio: None,
                image_ref: None,
                prototype: None,
                faction_id: None,
                locked_fields: None,
                last_chapter: None,
            },
        )
        .expect("建实体");
    }
}

/// 直插一张作战卡（beats 全部只出现沈砚，cast 存实体 id）。
fn setup_card(ctx: &AppContext, book_id: &str, chapter_id: &str, beat_count: usize) {
    let cast_ids = ctx
        .codex_entities(book_id)
        .expect("列实体")
        .into_iter()
        .filter(|entity| entity.name == "沈砚")
        .map(|entity| entity.id)
        .collect::<Vec<_>>();
    let beats: Vec<codex::Beat> = (0..beat_count)
        .map(|index| codex::Beat {
            cast: cast_ids.clone(),
            goal: format!("第{}拍目标", index + 1),
            obstacle: "锁坏了".to_string(),
            entry_state: "站在门外".to_string(),
            exit_state: "进了门".to_string(),
        })
        .collect();
    let record = codex::ChapterPlanRecord {
        chapter_id: chapter_id.to_string(),
        book_id: book_id.to_string(),
        intent: String::new(),
        goal: "夺回钥匙".to_string(),
        cast: serde_json::to_string(&cast_ids).unwrap(),
        location_id: None,
        threads: "[]".to_string(),
        ending_mood: "压抑".to_string(),
        conflicts: "[]".to_string(),
        beats: serde_json::to_string(&beats).unwrap(),
        constraints: "[]".to_string(),
        updated_at: "2026-01-01T00:00:00Z".to_string(),
    };
    ctx.store()
        .with_conn(|conn| codex::upsert_chapter_plan(conn, &record))
        .expect("插作战卡");
}

// ---------- 假网关 ----------

/// 一轮脚本回复：
/// - `Text`：chat_stream 不带工具（Write 槽位出文）或 Agent 的收尾回答；
/// - `Chat`：chat() 非流式 JSON（审核）；
/// - `Tool`：chat_stream 带工具（编排 Agent 的工具调用轮）。
#[derive(Clone, Debug)]
enum Round {
    Text(&'static str),
    Chat(String),
    Tool(&'static str, serde_json::Value),
}

fn chat_round(value: serde_json::Value) -> Round {
    Round::Chat(value.to_string())
}

/// Agent 调 offer_outlines 的脚本轮。
fn offer_outlines_tool() -> Round {
    Round::Tool(
        "offer_outlines",
        json!({
            "options": [
                { "summary": "沈砚推门而入。", "offPlan": false },
                { "summary": "沈砚在门外徘徊。", "offPlan": false },
                { "summary": "沈砚转身离开。", "offPlan": false }
            ]
        }),
    )
}

/// Agent 调 write_beat 的脚本轮。
fn write_beat_tool(notes: &str) -> Round {
    Round::Tool("write_beat", json!({ "notes": notes }))
}

struct ScriptGateway {
    rounds: Mutex<VecDeque<Round>>,
    requests: Mutex<Vec<ChatRequest>>,
}

impl ScriptGateway {
    fn new(rounds: Vec<Round>) -> Arc<Self> {
        Arc::new(Self {
            rounds: Mutex::new(rounds.into_iter().collect()),
            requests: Mutex::new(Vec::new()),
        })
    }

    fn pop(&self) -> Round {
        self.rounds
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Round::Text("（脚本回复已用尽，直接收尾）"))
    }
}

impl ModelGateway for ScriptGateway {
    fn chat(&self, request: ChatRequest) -> AppResult<ChatResponse> {
        self.requests.lock().unwrap().push(request);
        let content = match self.pop() {
            Round::Chat(content) => content,
            other => panic!("chat() 收到非 Chat 轮次：{other:?}"),
        };
        Ok(ChatResponse {
            content,
            tool_calls: Vec::new(),
            prompt_tokens: None,
            completion_tokens: None,
        })
    }

    fn chat_stream(
        &self,
        request: ChatRequest,
        on_delta: &mut dyn FnMut(&str) -> bool,
        _on_reasoning: &mut dyn FnMut(&str),
        _on_tool_args: &mut dyn FnMut(&str, &str, &str),
    ) -> AppResult<ChatResponse> {
        let with_tools = !request.tools.is_empty();
        self.requests.lock().unwrap().push(request);
        let round = self.pop();
        match round {
            Round::Text(content) => {
                let chars: Vec<char> = content.chars().collect();
                for chunk in chars.chunks(40) {
                    let piece: String = chunk.iter().collect();
                    if !on_delta(&piece) {
                        break;
                    }
                }
                Ok(ChatResponse {
                    content: content.to_string(),
                    tool_calls: Vec::new(),
                    prompt_tokens: None,
                    completion_tokens: None,
                })
            }
            Round::Tool(name, arguments) => {
                assert!(with_tools, "工具轮次只应出现在 Agent 的请求里");
                Ok(ChatResponse {
                    content: String::new(),
                    tool_calls: vec![ToolCallOut {
                        id: "call-1".to_string(),
                        name: name.to_string(),
                        arguments,
                    }],
                    prompt_tokens: None,
                    completion_tokens: None,
                })
            }
            Round::Chat(content) => {
                // 审核已改流式：JSON 整体返回，不产生增量。
                Ok(ChatResponse {
                    content,
                    tool_calls: Vec::new(),
                    prompt_tokens: None,
                    completion_tokens: None,
                })
            }
        }
    }

    fn list_models(&self) -> AppResult<Vec<RemoteModelDto>> {
        Ok(Vec::new())
    }
}

/// 两个槽位共用同一个假网关。
struct SharedGateways {
    gateway: Arc<ScriptGateway>,
}

impl ProseGateways for SharedGateways {
    fn write(&self) -> Arc<dyn ModelGateway> {
        self.gateway.clone()
    }
    fn discuss(&self) -> Arc<dyn ModelGateway> {
        self.gateway.clone()
    }
    fn write_params(&self) -> (&str, f64, i64) {
        ("mock-model", 0.7, 32_000)
    }
    fn discuss_params(&self) -> (&str, f64, i64) {
        ("mock-model", 0.7, 32_000)
    }
}

// ---------- 测试辅助 ----------

fn advance(ctx: &AppContext, gateways: &SharedGateways, run_id: &str) -> prose::ProseRunDto {
    prose::advance_core(
        ctx.store(),
        gateways,
        run_id,
        Some(Arc::new(AtomicBool::new(false))),
        |_| {},
        |_, _| {},
        |_| {},
    )
    .expect("推进成功")
}

fn record_of(ctx: &AppContext, run_id: &str) -> ProseRunRecord {
    ctx.store()
        .with_conn(|conn| prose_run::find_prose_run(conn, run_id))
        .expect("查运行")
        .expect("运行存在")
}

fn set_chapter_content(ctx: &AppContext, chapter_id: &str, content: &str) {
    ctx.store()
        .with_conn(|conn| chapter::set_content(conn, chapter_id, content, &now_iso()))
        .expect("写正文");
}

fn chapter_content(ctx: &AppContext, chapter_id: &str) -> String {
    ctx.store()
        .with_conn(|conn| {
            Ok(chapter::find(conn, chapter_id)
                .expect("查章节")
                .expect("章节存在")
                .content)
        })
        .expect("读正文")
}

fn review_pass() -> Round {
    chat_round(json!({ "verdict": "pass" }))
}

const HEAD: &str = "开头一段。";
const D0: &str = "沈砚推开门，灯芯爆了一下。他攥紧钥匙，指节发白。";
const D0_REVISED: &str = "沈砚推开门，灯没有爆。他把钥匙攥得更紧了。";
const MISATTRIB_DRAFT: &str = "沈砚推开门，阿七在阴影里点头，灯芯爆了一下。";

/// 建书、建卡并把正文写成 HEAD，然后启动并写完一拍日常档。
fn finished_one_beat_daily() -> (AppContext, String, String, prose::ProseRunDto) {
    let (ctx, book_id, chapter_id) = fixture();
    setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, 1);
    set_chapter_content(&ctx, &chapter_id, HEAD);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(D0),
            review_pass(),
        ]),
    };
    let run = ctx
        .start_prose_run(
            &book_id,
            &chapter_id,
            Tier::Daily,
            Some("打样文本。".to_string()),
            None,
            None,
        )
        .expect("启动日常档");
    advance(&ctx, &gateways, &run.id); // 发梗概后暂停
    ctx.choose_outline(&run.id, "o1", None).expect("选梗概");
    let run = advance(&ctx, &gateways, &run.id);
    assert_eq!(run.state, RunState::Finished);
    assert_eq!(chapter_content(&ctx, &chapter_id), format!("{HEAD}\n\n{D0}"));
    (ctx, book_id, chapter_id, run)
}

// ---------- 原位重写 ----------

#[test]
fn revise_replaces_last_paragraph_in_place() {
    let (ctx, book_id, chapter_id, run) = finished_one_beat_daily();

    let outcome = ctx
        .revise_last_beat(&book_id, &chapter_id, "换一个更克制的写法")
        .expect("提修改意见");
    assert_eq!(outcome.run.state, RunState::Writing, "新运行直接进入出文状态");
    assert_eq!(outcome.run.tier, Tier::Daily);
    assert_eq!(outcome.run.beat_index, 0);
    let first = outcome.run.log.first().expect("有日志");
    assert_eq!(first.kind, "choice");
    assert_eq!(first.payload["reviseOfRunId"], run.id);
    assert_eq!(first.payload["feedback"], "换一个更克制的写法");
    assert_eq!(
        first.payload["summary"], "沈砚推门而入。",
        "梗概沿用原运行的选择"
    );
    let record = record_of(&ctx, &outcome.run.id);
    assert_eq!(record.sample_text, None, "新运行不带打样");
    assert_eq!(
        record.card_snapshot,
        record_of(&ctx, &run.id).card_snapshot,
        "卡快照沿用原运行的"
    );

    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            write_beat_tool("换写法"),
            Round::Text(D0_REVISED),
            review_pass(),
        ]),
    };
    let revised = advance(&ctx, &gateways, &outcome.run.id);
    assert_eq!(revised.state, RunState::Finished);

    // 原段落被整段替换：新文本在、原文不在、前置段落原样保留。
    let content = chapter_content(&ctx, &chapter_id);
    assert_eq!(content, format!("{HEAD}\n\n{D0_REVISED}"));
    assert!(!content.contains(D0), "原段落不再出现在正文里");
    assert_eq!(
        record_of(&ctx, &outcome.run.id).last_inserted_text.as_deref(),
        Some(D0_REVISED)
    );
}

#[test]
fn revise_rejects_manually_modified_paragraph() {
    let (ctx, book_id, chapter_id, _run) = finished_one_beat_daily();
    set_chapter_content(&ctx, &chapter_id, &format!("{HEAD}\n\n{}改了一个字。", D0.trim_end_matches('。')));

    let error = ctx
        .revise_last_beat(&book_id, &chapter_id, "意见")
        .expect_err("手动改过应拒绝");
    assert!(matches!(error, AppError::Validation(message) if message.contains("手动修改")));
    assert!(
        !chapter_content(&ctx, &chapter_id).is_empty(),
        "正文保持不变"
    );
}

#[test]
fn revise_without_paragraph_is_rejected() {
    let (ctx, book_id, chapter_id) = fixture();
    setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, 1);
    // 本章没有日常档运行。
    let error = ctx
        .revise_last_beat(&book_id, &chapter_id, "意见")
        .expect_err("没有可重写的段落");
    assert!(matches!(error, AppError::Validation(message) if message.contains("没有可以重写的段落")));
}

#[test]
fn revise_capped_keeps_content_until_author_accepts() {
    let (ctx, book_id, chapter_id, _run) = finished_one_beat_daily();

    let outcome = ctx
        .revise_last_beat(&book_id, &chapter_id, "别让阿七出场")
        .expect("提修改意见");
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            write_beat_tool("别让阿七出场"),
            Round::Text(MISATTRIB_DRAFT),
            review_pass(),
            Round::Text(MISATTRIB_DRAFT),
            review_pass(),
            Round::Text(MISATTRIB_DRAFT),
            review_pass(),
        ]),
    };
    let capped = advance(&ctx, &gateways, &outcome.run.id);
    assert_eq!(capped.state, RunState::Capped, "重写两次仍命中则封顶");
    assert_eq!(
        chapter_content(&ctx, &chapter_id),
        format!("{HEAD}\n\n{D0}"),
        "封顶时正文不动"
    );

    // 作者裁决「照样替换」：原位替换后才动正文。
    let accepted = ctx
        .resolve_capped(&outcome.run.id, "accept", None)
        .expect("接受替换");
    assert_eq!(accepted.run.state, RunState::Landed);
    assert!(accepted.chapter_content.is_some());
    let content = chapter_content(&ctx, &chapter_id);
    assert_eq!(content, format!("{HEAD}\n\n{MISATTRIB_DRAFT}"));
    assert!(!content.contains(D0), "原段落已被替换掉");
    let finished = advance(&ctx, &gateways, &outcome.run.id);
    assert_eq!(finished.state, RunState::Finished);
    assert_eq!(
        record_of(&ctx, &outcome.run.id).tier, "daily",
        "原位重写运行仍是日常档"
    );
}

#[test]
fn revise_request_carries_feedback_and_previous_draft() {
    let (ctx, book_id, chapter_id, _run) = finished_one_beat_daily();

    let outcome = ctx
        .revise_last_beat(&book_id, &chapter_id, "少用感叹号")
        .expect("提修改意见");
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            write_beat_tool("少用感叹号"),
            Round::Text(D0_REVISED),
            review_pass(),
        ]),
    };
    advance(&ctx, &gateways, &outcome.run.id);

    // 出文与审核请求都带【修改意见】与【上一稿】两块（第一份是 Agent
    // 回合的任务提示，不含装配结果）。
    let requests = gateways.gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3, "Agent 回合 + 一次出文 + 一次模型审核");
    for request in requests.iter().skip(1) {
        let user = &request.messages[1].content;
        assert!(user.contains("【修改意见】少用感叹号"), "带修改意见");
        assert!(user.contains("【上一稿】"), "带上一稿");
        assert!(user.contains(D0), "上一稿是原段落原文");
    }
}

// ---------- 回滚 ----------

const B0: &str = "沈砚推开门，灯芯爆了一下。他攥紧钥匙，指节发白。";
const B1: &str = "沈砚把钥匙放进内袋，沿着走廊往前走。";
const B2: &str = "走廊尽头的窗透进天光，他停住了脚步。";
const B1_REVISED: &str = "沈砚收好钥匙，转身走向楼梯。";
const B2_REVISED: &str = "楼梯口的风灌进来，他拉紧了衣领。";

/// 三拍全托跑完，正文是三段拼接。
fn finished_three_beat_auto() -> (AppContext, String, String, prose::ProseRunDto) {
    let (ctx, book_id, chapter_id) = fixture();
    setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, 3);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            write_beat_tool("第 1 拍走向"),
            Round::Text(B0),
            review_pass(),
            write_beat_tool("第 2 拍走向"),
            Round::Text(B1),
            review_pass(),
            write_beat_tool("第 3 拍走向"),
            Round::Text(B2),
            review_pass(),
            Round::Text("三拍全部完成。"),
        ]),
    };
    let run = ctx
        .start_prose_run(&book_id, &chapter_id, Tier::Auto, None, None, None)
        .expect("启动全托档");
    let run = advance(&ctx, &gateways, &run.id);
    assert_eq!(run.state, RunState::Finished);
    assert_eq!(
        chapter_content(&ctx, &chapter_id),
        format!("{B0}\n\n{B1}\n\n{B2}")
    );
    (ctx, book_id, chapter_id, run)
}

#[test]
fn rollback_to_first_beat_regenerates_and_finishes() {
    let (ctx, _, chapter_id, run) = finished_three_beat_auto();

    let outcome = ctx.rollback_prose_run(&run.id, 1).expect("回滚到第 1 拍");
    assert_eq!(outcome.run.state, RunState::Choosing);
    assert_eq!(outcome.run.beat_index, 1);
    assert_eq!(
        outcome.chapter_content.as_deref(),
        Some(B0),
        "正文只剩第 0 拍的文本"
    );
    assert_eq!(chapter_content(&ctx, &chapter_id), B0);
    let record = record_of(&ctx, &run.id);
    assert_eq!(record.last_inserted_text.as_deref(), Some(B0));
    let rollback_entry = outcome
        .run
        .log
        .clone()
        .into_iter()
        .find(|entry| entry.kind == "rollback")
        .expect("rollback 日志");
    assert_eq!(rollback_entry.beat, 1);
    assert_eq!(rollback_entry.payload["toBeat"], 1);
    assert!(
        !outcome
            .run
            .log
            .iter()
            .any(|entry| entry.kind == "landed" && entry.beat >= 1),
        "该拍及之后的旧日志已清掉，走向由 Agent 重新定"
    );

    // 推进后从第 1 拍直接重写（全托档选择由 Agent 做出），之前的拍不再动。
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            write_beat_tool("第 2 拍走向"),
            Round::Text(B1_REVISED),
            review_pass(),
            write_beat_tool("第 3 拍走向"),
            Round::Text(B2_REVISED),
            review_pass(),
            Round::Text("剩下两拍完成。"),
        ]),
    };
    let finished = advance(&ctx, &gateways, &run.id);
    assert_eq!(finished.state, RunState::Finished);
    assert_eq!(
        chapter_content(&ctx, &chapter_id),
        format!("{B0}\n\n{B1_REVISED}\n\n{B2_REVISED}")
    );
}

#[test]
fn rollback_to_first_beat_clears_last_inserted_text() {
    let (ctx, _, _, run) = finished_three_beat_auto();
    let outcome = ctx.rollback_prose_run(&run.id, 0).expect("回滚到开头");
    assert_eq!(outcome.chapter_content.as_deref(), Some(""), "三拍全撤");
    let record = record_of(&ctx, &run.id);
    assert_eq!(record.last_inserted_text, None, "to_beat 为 0 时置空");
    assert_eq!(record.beat_index, 0);
}

#[test]
fn rollback_rejects_modified_tail_and_invalid_targets() {
    let (ctx, _, chapter_id, run) = finished_three_beat_auto();

    // 日常档不支持回滚。
    let (daily_ctx, _, _, daily_run) = finished_one_beat_daily();
    let error = daily_ctx
        .rollback_prose_run(&daily_run.id, 0)
        .expect_err("只有全托档支持回滚");
    assert!(matches!(error, AppError::Validation(message) if message.contains("全托")));

    // 超出节拍范围。
    let error = ctx
        .rollback_prose_run(&run.id, 3)
        .expect_err("to_beat 必须小于节拍总数");
    assert!(matches!(error, AppError::Validation(_)));

    // 正文末尾与记录不一致。
    set_chapter_content(&ctx, &chapter_id, &format!("{B0}\n\n{B1}\n\n{B2}\n后记。"));
    let error = ctx
        .rollback_prose_run(&run.id, 1)
        .expect_err("正文被手动修改应拒绝");
    assert!(matches!(error, AppError::Validation(message) if message.contains("手动修改")));
    assert_eq!(
        record_of(&ctx, &run.id).state, "finished",
        "回滚失败不动运行"
    );
}
