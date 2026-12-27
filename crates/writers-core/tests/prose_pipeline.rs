//! 03 阶段流水线测试（ADR 0008 后）：补卡自纠、梗概、出文、审核与入稿，
//! 全部用假网关跑通。脚本回复顺序与新回合序列对齐：
//! chat_stream 带工具 = 编排 Agent 的工具调用轮；不带工具 = Write 槽位出文；
//! Chat 轮 = 审核 / 补卡等 JSON（经 chat_stream 消费，无增量）。

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde_json::json;
use writers_core::commands::prose::{self, ProseGateways, RunState, Tier};
use writers_core::commands::AppContext;
use writers_core::llm::{ChatRequest, ChatResponse, ModelGateway, ToolCallOut};
use writers_core::shared::error::AppResult;
use writers_core::shared::dto::{BookInput, CodexEntityInput, CodexStyleProfileInput, RemoteModelDto};
use writers_core::store::prose_run::ProseRunRecord;
use writers_core::store::{chapter, codex, prose_run};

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

/// 建两个实体：沈砚（别名沈先生）与阿七，返回 (沈砚 id, 阿七 id)。
fn setup_entities(ctx: &AppContext, book_id: &str) -> (String, String) {
    let shen = ctx
        .save_codex_entity(
            book_id,
            CodexEntityInput {
                id: None,
                category: "character".to_string(),
                name: "沈砚".to_string(),
                aliases: vec!["沈先生".to_string()],
                summary: Some("追查青铜钥匙的主角".to_string()),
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
        .expect("建沈砚");
    let qi = ctx
        .save_codex_entity(
            book_id,
            CodexEntityInput {
                id: None,
                category: "character".to_string(),
                name: "阿七".to_string(),
                aliases: vec![],
                summary: Some("暗巷里的线人".to_string()),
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
        .expect("建阿七");
    (shen.id, qi.id)
}

/// 直插一张作战卡（beats 全部用给定 cast），节拍数 = beat_count。
fn setup_card(ctx: &AppContext, book_id: &str, chapter_id: &str, cast_ids: &[String], beat_count: usize) {
    let beats: Vec<codex::Beat> = (0..beat_count)
        .map(|index| codex::Beat {
            cast: cast_ids.to_vec(),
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
        cast: serde_json::to_string(cast_ids).unwrap(),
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

fn setup_style(ctx: &AppContext, book_id: &str, banned: &[&str]) {
    ctx.save_codex_style_profile(
        book_id,
        CodexStyleProfileInput {
            banned_words: Some(banned.iter().map(|item| item.to_string()).collect()),
            must_keep: None,
            character_voice: None,
        },
    )
    .expect("存文风档案");
}

// ---------- 假网关 ----------

/// 一轮脚本回复：
/// - `Text`：chat_stream 不带工具（Write 槽位出文）或 Agent 的收尾回答；
/// - `Chat`：审核 / 补卡的 JSON（审核与补卡已改流式，经 chat_stream 消费）；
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

fn generate_card_tool() -> Round {
    Round::Tool("generate_card", json!({}))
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
                // 按每段 40 个字符调用 on_delta。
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
            Round::Chat(content) => {
                // 审核 / 补卡的 JSON：整体返回，不产生增量。
                Ok(ChatResponse {
                    content,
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

fn advance(
    ctx: &AppContext,
    gateways: &SharedGateways,
    run_id: &str,
    cancelled: bool,
) -> prose::ProseRunDto {
    prose::advance_core(
        ctx.store(),
        gateways,
        run_id,
        Some(Arc::new(AtomicBool::new(cancelled))),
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

/// 模型审核通过的回复。
fn review_pass() -> Round {
    chat_round(json!({ "verdict": "pass" }))
}

const CLEAN_DRAFT: &str = "沈砚推开门，灯芯爆了一下。他攥紧钥匙，指节发白。";
const OFFPLAN_DRAFT: &str = "沈砚推开门，阿七在阴影里点头。";
const MISATTRIB_DRAFT: &str = "沈砚推开门，阿七在阴影里点头，灯芯爆了一下。";

fn conflict_plan_json() -> serde_json::Value {
    json!({
        "goal": "夺回钥匙",
        "cast": ["沈砚"],
        "location": null,
        "threads": [],
        "endingMood": "压抑",
        "beats": [
            { "cast": ["沈砚", "幽灵"], "goal": "进门", "obstacle": "锁坏了",
              "entryState": "站在门外", "exitState": "进了门" }
        ],
        "constraints": []
    })
}

fn clean_plan_json() -> serde_json::Value {
    json!({
        "goal": "夺回钥匙",
        "cast": ["沈砚"],
        "location": null,
        "threads": [],
        "endingMood": "压抑",
        "beats": [
            { "cast": ["沈砚"], "goal": "进门", "obstacle": "锁坏了",
              "entryState": "站在门外", "exitState": "进了门" }
        ],
        "constraints": []
    })
}

// ---------- 用例 ----------

#[test]
fn lazy_flow_pauses_and_advances_beat() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, &[shen_id], 2);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(CLEAN_DRAFT),
            review_pass(),
            offer_outlines_tool(), // 第 2 拍的梗概
        ]),
    };

    let run = ctx
        .start_prose_run(&book_id, &chapter_id, Tier::Lazy, None, None, None)
        .expect("启动偷懒档");
    assert_eq!(run.state, RunState::Choosing);
    assert_eq!(run.sample_text, None, "偷懒档不存打样");

    // 第一次推进：发梗概后暂停等作者选。
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Choosing);
    assert_eq!(
        run.log.iter().filter(|entry| entry.kind == "outlines").count(),
        1
    );

    // 作者选梗概后推进：一拍入稿，进入第 2 拍的发梗概后暂停。
    ctx.choose_outline(&run.id, "o1", None).expect("选梗概");
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Choosing);
    assert_eq!(run.beat_index, 1);

    let record = record_of(&ctx, &run.id);
    assert_eq!(
        record.last_inserted_text.as_deref(),
        Some(CLEAN_DRAFT),
        "last_inserted_text 与入稿文本一致"
    );
    assert!(
        chapter_content(&ctx, &chapter_id).ends_with(CLEAN_DRAFT),
        "章节正文末尾是新文本"
    );
}

#[test]
fn daily_finishes_one_beat_and_request_context() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, &[shen_id], 1);
    setup_style(&ctx, &book_id, &["终究"]);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(CLEAN_DRAFT),
            review_pass(),
        ]),
    };

    let sample = "他攥紧钥匙，指节发白。";
    let run = ctx
        .start_prose_run(
            &book_id,
            &chapter_id,
            Tier::Daily,
            Some(sample.to_string()),
            Some("让雨一直下".to_string()),
            None,
        )
        .expect("启动日常档");
    assert_eq!(run.sample_text.as_deref(), Some(sample), "日常档存打样");

    // 日常档在发梗概后暂停，作者选完才出文。
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Choosing);
    ctx.choose_outline(&run.id, "o1", None).expect("选梗概");
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Finished, "日常档一拍后即完成");
    assert_eq!(run.beat_index, 0);

    // 出文请求：包含作者补充、打样原文与禁用句式。
    // 请求顺序：Agent 发梗概回合 + Agent 写拍回合 + 出文 + 模型审核。
    let requests = gateways.gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 4, "两个 Agent 回合 + 一次出文 + 一次模型审核");
    let draft_user = &requests[2].messages[1].content;
    assert!(draft_user.contains("【作者补充】"), "传入 intent 时包含作者补充");
    assert!(draft_user.contains("让雨一直下"));
    assert!(draft_user.contains(sample), "请求里包含打样原文");
    assert!(draft_user.contains("【禁用句式】"));
    assert!(draft_user.contains("终究"), "禁用句式逐条列出");
}

#[test]
fn card_fill_with_conflicts_stops_for_confirmation() {
    // 偷懒档：Agent 补卡，卡有冲突时停在 AwaitingCard。
    let (ctx, book_id, chapter_id) = fixture();
    setup_entities(&ctx, &book_id);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            generate_card_tool(),
            chat_round(conflict_plan_json()),
        ]),
    };
    let run = ctx
        .start_prose_run(&book_id, &chapter_id, Tier::Lazy, None, None, None)
        .expect("启动偷懒档（无卡补卡）");
    assert_eq!(run.state, RunState::FillingCard, "无卡时进入补卡状态");
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::AwaitingCard, "补卡有冲突时停下");
    assert!(
        run.log.iter().all(|entry| entry.kind == "agentStep"),
        "只有 agentStep 日志，没有决策日志"
    );
    assert!(chapter_content(&ctx, &chapter_id).is_empty(), "正文没有变化");

    let outcome = ctx.confirm_prose_card(&run.id).expect("确认作战卡");
    assert_eq!(outcome.run.state, RunState::Choosing);
    let confirmed = outcome
        .run
        .log
        .iter()
        .find(|entry| entry.kind == "choice")
        .expect("有 choice 日志");
    assert_eq!(confirmed.beat, 0);
    assert_eq!(confirmed.payload["confirmedCard"], true);

    // 全托档：同样情况下不停，同一回合继续 write_beat 写完。
    let (ctx, book_id, chapter_id) = fixture();
    setup_entities(&ctx, &book_id);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            generate_card_tool(),
            chat_round(conflict_plan_json()),
            write_beat_tool("推门进门"),
            Round::Text(CLEAN_DRAFT),
            review_pass(),
            Round::Text("本章完成。"),
        ]),
    };
    let run = ctx
        .start_prose_run(&book_id, &chapter_id, Tier::Auto, None, None, None)
        .expect("启动全托档");
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Finished, "全托补卡后同一回合写完");
    assert!(
        chapter_content(&ctx, &chapter_id).ends_with(CLEAN_DRAFT),
        "正文已入稿"
    );
}

#[test]
fn card_fill_without_conflicts_goes_straight_to_choosing() {
    let (ctx, book_id, chapter_id) = fixture();
    setup_entities(&ctx, &book_id);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            generate_card_tool(),
            chat_round(clean_plan_json()),
            offer_outlines_tool(),
        ]),
    };
    let run = ctx
        .start_prose_run(&book_id, &chapter_id, Tier::Lazy, None, None, None)
        .expect("启动偷懒档");
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Choosing, "补卡无冲突接着发梗概");
    assert_eq!(
        run.log.iter().filter(|entry| entry.kind == "outlines").count(),
        1
    );
    let record = record_of(&ctx, &run.id);
    let snapshot = prose::CardSnapshot::parse(&record.card_snapshot);
    assert_eq!(snapshot.beats.len(), 1, "补出的卡进了快照");
}

#[test]
fn card_fill_retries_after_validation_error() {
    // 补卡校验失败（禁令超过 50 字）→ 工具错误回灌给 Agent → 第二次回复
    // 合法卡。校验错误自纠，不抛给作者（advance 返回 Ok）。
    let (ctx, book_id, chapter_id) = fixture();
    setup_entities(&ctx, &book_id);
    let overlong = "不".repeat(51);
    let bad_plan = json!({
        "goal": "夺回钥匙",
        "cast": ["沈砚"],
        "location": null,
        "threads": [],
        "endingMood": "压抑",
        "beats": [
            { "cast": ["沈砚"], "goal": "进门", "obstacle": "锁坏了",
              "entryState": "站在门外", "exitState": "进了门" }
        ],
        "constraints": [overlong]
    });
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            generate_card_tool(),
            chat_round(bad_plan),
            generate_card_tool(),
            chat_round(clean_plan_json()),
            offer_outlines_tool(),
        ]),
    };
    let run = ctx
        .start_prose_run(&book_id, &chapter_id, Tier::Lazy, None, None, None)
        .expect("启动偷懒档");
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Choosing, "校验失败自纠后正常发梗概");
    assert!(
        !run.log.iter().any(|entry| entry.kind == "blocked"),
        "校验错误不应阻塞运行"
    );
    let record = record_of(&ctx, &run.id);
    let snapshot = prose::CardSnapshot::parse(&record.card_snapshot);
    assert_eq!(snapshot.beats.len(), 1, "第二次补卡成功");
    assert_eq!(snapshot.constraints, Vec::<String>::new());
}

#[test]
fn auto_runs_three_beats_end_to_end() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, &[shen_id], 3);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            write_beat_tool("第 1 拍走向"),
            Round::Text(CLEAN_DRAFT),
            review_pass(),
            write_beat_tool("第 2 拍走向"),
            Round::Text(CLEAN_DRAFT),
            review_pass(),
            write_beat_tool("第 3 拍走向"),
            Round::Text(CLEAN_DRAFT),
            review_pass(),
            Round::Text("三拍全部完成。"),
        ]),
    };

    let run = ctx
        .start_prose_run(&book_id, &chapter_id, Tier::Auto, None, None, None)
        .expect("启动全托档");
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Finished, "三个节拍一个回合内跑完");

    // 每一拍都有一条 by = agent 的 choice（走向记在 summary）。
    let agent_choices: Vec<_> = run
        .log
        .iter()
        .filter(|entry| entry.kind == "choice" && entry.payload["by"] == "agent")
        .collect();
    assert_eq!(agent_choices.len(), 3);
    for (index, entry) in agent_choices.iter().enumerate() {
        assert_eq!(entry.beat, index as u64);
        assert!(
            entry.payload["summary"]
                .as_str()
                .unwrap_or_default()
                .contains("第"),
            "自定走向记入 choice 日志"
        );
    }
    // 三拍都入稿。
    let landed = run
        .log
        .iter()
        .filter(|entry| entry.kind == "landed")
        .count();
    assert_eq!(landed, 3);
}

#[test]
fn daily_caps_after_two_failed_rewrites() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, qi_id) = setup_entities(&ctx, &book_id);
    // 阿七是 active 实体但不在本拍出场人物里。
    setup_card(&ctx, &book_id, &chapter_id, &[shen_id.clone()], 1);
    let _ = qi_id;
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(MISATTRIB_DRAFT),
            review_pass(),
            Round::Text(MISATTRIB_DRAFT),
            review_pass(),
            Round::Text(MISATTRIB_DRAFT),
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
    advance(&ctx, &gateways, &run.id, false); // 发梗概后暂停
    ctx.choose_outline(&run.id, "o1", None).expect("选梗概");
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Capped, "重写两次仍命中则封顶");
    let revises = run
        .log
        .iter()
        .filter(|entry| entry.kind == "revise")
        .count();
    assert_eq!(revises, 2);
    assert!(chapter_content(&ctx, &chapter_id).is_empty(), "未入稿");
}

#[test]
fn auto_lands_capped_draft_with_failed_review() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, &[shen_id], 1);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            write_beat_tool("推门进门"),
            Round::Text(OFFPLAN_DRAFT),
            review_pass(),
            Round::Text(OFFPLAN_DRAFT),
            review_pass(),
            Round::Text(OFFPLAN_DRAFT),
            review_pass(),
            Round::Text("本章完成。"),
        ]),
    };

    let run = ctx
        .start_prose_run(&book_id, &chapter_id, Tier::Auto, None, None, None)
        .expect("启动全托档");
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Finished, "全托封顶后照样入稿");

    let landed = run
        .log
        .iter()
        .rev()
        .find(|entry| entry.kind == "landed")
        .expect("landed 日志");
    assert_eq!(landed.payload["passedReview"], false);
    let issues = landed.payload["issues"].as_array().expect("问题清单");
    assert!(
        issues
            .iter()
            .any(|issue| issue["type"] == "misattrib"),
        "问题清单里有出场人越界"
    );
    assert!(
        chapter_content(&ctx, &chapter_id).contains("阿七"),
        "未过审的稿子也入稿"
    );
}

#[test]
fn banned_word_is_caught_by_code_checks() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, &[shen_id], 1);
    setup_style(&ctx, &book_id, &["终究"]);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text("沈砚推开门。他终究还是走了。"),
            review_pass(),
            Round::Text(CLEAN_DRAFT),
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
    advance(&ctx, &gateways, &run.id, false);
    ctx.choose_outline(&run.id, "o1", None).expect("选梗概");
    let run = advance(&ctx, &gateways, &run.id, false);

    // 第一稿被禁用句式拦下：进过一轮修订后重写干净并入稿。
    let review = run
        .log
        .iter()
        .find(|entry| entry.kind == "review")
        .expect("review 日志");
    let issues = review.payload["issues"].as_array().expect("问题清单");
    assert!(
        issues.iter().any(|issue| issue["type"] == "purple"),
        "禁用句式被代码检查拦下"
    );
    assert_eq!(run.state, RunState::Finished, "重写干净后正常入稿完成");
}

#[test]
fn cancel_at_entry_blocks_without_touching_content() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, &[shen_id], 1);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![]),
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
    let run = advance(&ctx, &gateways, &run.id, true);
    assert_eq!(run.state, RunState::Blocked);
    let last = run.log.last().expect("blocked 日志");
    assert_eq!(last.kind, "blocked");
    assert_eq!(last.payload["reason"], "用户取消");
    assert!(chapter_content(&ctx, &chapter_id).is_empty(), "正文没有变化");
}

#[test]
fn resolve_capped_accept_lands_and_finishes() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, &[shen_id], 1);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(MISATTRIB_DRAFT),
            review_pass(),
            Round::Text(MISATTRIB_DRAFT),
            review_pass(),
            Round::Text(MISATTRIB_DRAFT),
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
    advance(&ctx, &gateways, &run.id, false);
    ctx.choose_outline(&run.id, "o1", None).expect("选梗概");
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Capped);

    let outcome = ctx.resolve_capped(&run.id, "accept", None).expect("接受入稿");
    assert_eq!(outcome.run.state, RunState::Landed, "接受后先入稿");
    assert!(outcome.chapter_content.is_some(), "返回入稿后的整章正文");
    assert!(
        chapter_content(&ctx, &chapter_id).contains("阿七"),
        "作者接受未过审的稿子"
    );
    // Landed → Finished 由推进循环收尾（不再消耗任何 LLM 轮次）。
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Finished, "日常档接受后完成");

    // 非法的 resume：Finished 不可恢复。
    let error = ctx.resume_prose_run(&run.id).expect_err("终态不可恢复");
    assert!(matches!(error, writers_core::AppError::Validation(_)));
}

#[test]
fn resolve_capped_revise_rewrites_with_feedback() {
    // 封顶裁决「带意见重写」：归一为 Writing 重新出文，通过后入稿完成。
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, &[shen_id], 1);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(MISATTRIB_DRAFT),
            review_pass(),
            Round::Text(MISATTRIB_DRAFT),
            review_pass(),
            Round::Text(MISATTRIB_DRAFT),
            review_pass(),
            write_beat_tool("把阿七删掉"),
            Round::Text(CLEAN_DRAFT),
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
    advance(&ctx, &gateways, &run.id, false);
    ctx.choose_outline(&run.id, "o1", None).expect("选梗概");
    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Capped);

    let outcome = ctx
        .resolve_capped(&run.id, "revise", Some("把阿七删掉".to_string()))
        .expect("带意见重写");
    assert_eq!(outcome.run.state, RunState::Revising);

    let run = advance(&ctx, &gateways, &run.id, false);
    assert_eq!(run.state, RunState::Finished, "重写通过后入稿完成");
    assert!(
        chapter_content(&ctx, &chapter_id).ends_with(CLEAN_DRAFT),
        "重写稿已入稿"
    );
    // 重写请求带作者意见（【修改意见】块）。
    let requests = gateways.gateway.requests.lock().unwrap();
    let rewrite_user = &requests[9].messages[1].content;
    assert!(rewrite_user.contains("把阿七删掉"), "重写请求带作者意见");
    assert!(
        rewrite_user.contains("【写手备注】"),
        "Agent 的 notes 以写手备注进入装配"
    );
}
