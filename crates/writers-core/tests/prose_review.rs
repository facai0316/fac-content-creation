//! 04 阶段流水线测试：模型审核与修订，复用 03 的假网关写法。
//! 脚本回复顺序与新回合序列（ADR 0008）对齐：chat_stream 带工具 = 编排
//! Agent 的工具调用轮；不带工具 = Write 槽位出文；chat() = 审核 JSON。

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde_json::json;
use writers_core::commands::prose::{self, ProseGateways, RunState, Tier};
use writers_core::commands::AppContext;
use writers_core::llm::{ChatRequest, ChatResponse, ModelGateway, ToolCallOut};
use writers_core::shared::error::AppResult;
use writers_core::shared::dto::{CodexEntityInput, RemoteModelDto};
use writers_core::store::{chapter, codex};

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
        .create_book(writers_core::shared::dto::BookInput {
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

/// 建两个实体：沈砚与阿七，返回 (沈砚 id, 阿七 id)。
fn setup_entities(ctx: &AppContext, book_id: &str) -> (String, String) {
    let shen = ctx
        .save_codex_entity(
            book_id,
            CodexEntityInput {
                id: None,
                category: "character".to_string(),
                name: "沈砚".to_string(),
                aliases: vec![],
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

/// 直插一张作战卡，节拍数 = beat_count。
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

// ---------- 假网关（复用 03 的写法） ----------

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

fn advance(
    ctx: &AppContext,
    gateways: &SharedGateways,
    run_id: &str,
) -> prose::ProseRunDto {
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

/// 模型审核不通过的回复：一条自定义问题。
fn review_fail(kind: &str, quote: &str, reason: &str, suggestion: &str) -> Round {
    chat_round(json!({
        "verdict": "fail",
        "issues": [
            { "type": kind, "quote": quote, "reason": reason, "suggestion": suggestion }
        ]
    }))
}

/// 模型审核不通过的回复：多条自定义问题。
fn review_fail_many(issues: &[serde_json::Value]) -> Round {
    chat_round(json!({ "verdict": "fail", "issues": issues }))
}

const CLEAN_DRAFT: &str = "沈砚推开门，灯芯爆了一下。他攥紧钥匙，指节发白。";
const REWRITE_DRAFT: &str = "沈砚把门推开，指节抵在门板上。";

/// 启动一拍一节的日常档运行。
fn start_daily_run(ctx: &AppContext, book_id: &str, chapter_id: &str, cast_ids: &[String]) -> String {
    setup_card(ctx, book_id, chapter_id, cast_ids, 1);
    let run = ctx
        .start_prose_run(
            book_id,
            chapter_id,
            Tier::Daily,
            Some("打样文本。".to_string()),
            None,
            None,
        )
        .expect("启动日常档");
    run.id
}

/// 日常档推进到发完梗概并选好（停在出文前）。
fn offer_and_choose(ctx: &AppContext, gateways: &SharedGateways, run_id: &str) {
    advance(ctx, gateways, run_id); // 发梗概后暂停
    ctx.choose_outline(run_id, "o1", None).expect("选梗概");
}

// ---------- 用例 ----------

#[test]
fn model_pass_lands_with_pass_verdict() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    let run_id = start_daily_run(&ctx, &book_id, &chapter_id, &[shen_id]);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(CLEAN_DRAFT),
            review_pass(),
        ]),
    };

    offer_and_choose(&ctx, &gateways, &run_id);
    let run = advance(&ctx, &gateways, &run_id);

    assert_eq!(run.state, RunState::Finished, "审核通过后入稿完成");
    let review = run
        .log
        .iter()
        .find(|entry| entry.kind == "review")
        .expect("review 日志");
    assert_eq!(review.payload["verdict"], "pass");
    assert_eq!(review.payload["dropped"], 0);
    let landed = run
        .log
        .iter()
        .find(|entry| entry.kind == "landed")
        .expect("landed 日志");
    assert!(landed.payload["passedReview"].is_null(), "通过审核的入稿不带 passedReview");
    assert!(chapter_content(&ctx, &chapter_id).ends_with(CLEAN_DRAFT));
}

#[test]
fn invalid_quote_is_dropped_and_treated_as_pass() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    let run_id = start_daily_run(&ctx, &book_id, &chapter_id, &[shen_id]);
    let reply = review_fail(
        "logic",
        "这句话不在草稿里面呀",
        "理由",
        "建议删掉",
    );
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(CLEAN_DRAFT),
            reply,
        ]),
    };

    offer_and_choose(&ctx, &gateways, &run_id);
    let run = advance(&ctx, &gateways, &run_id);

    assert_eq!(run.state, RunState::Finished, "唯一的问题被丢弃后按通过处理");
    let review = run
        .log
        .iter()
        .find(|entry| entry.kind == "review")
        .expect("review 日志");
    assert_eq!(review.payload["dropped"], 1);
    assert_eq!(review.payload["verdict"], "pass", "丢弃后按通过处理");
    assert!(
        review.payload["issues"].as_array().expect("问题清单").is_empty(),
        "有效问题清单为空"
    );
    assert!(chapter_content(&ctx, &chapter_id).ends_with(CLEAN_DRAFT), "已入稿");
}

#[test]
fn unknown_issue_type_is_normalized_to_logic() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    let run_id = start_daily_run(&ctx, &book_id, &chapter_id, &[shen_id]);
    let reply = review_fail(
        "weird-type",
        "他攥紧钥匙，指节发白",
        "理由",
        "建议删掉",
    );
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(CLEAN_DRAFT),
            reply,
            Round::Text(REWRITE_DRAFT),
            review_pass(),
        ]),
    };

    offer_and_choose(&ctx, &gateways, &run_id);
    let run = advance(&ctx, &gateways, &run_id);

    assert_eq!(run.state, RunState::Finished, "重写后通过");
    let review = run
        .log
        .iter()
        .find(|entry| entry.kind == "review")
        .expect("review 日志");
    let issues = review.payload["issues"].as_array().expect("问题清单");
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0]["type"], "logic", "非法 type 归一为 logic");
    assert_eq!(run.log.iter().filter(|entry| entry.kind == "revise").count(), 1);
}

#[test]
fn two_valid_issues_trigger_rewrite_with_suggestions() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    let run_id = start_daily_run(&ctx, &book_id, &chapter_id, &[shen_id]);
    let reply = review_fail_many(&[
        json!({
            "type": "logic",
            "quote": "他攥紧钥匙，指节发白",
            "reason": "行为与状态矛盾",
            "suggestion": "改成松开了钥匙"
        }),
        json!({
            "type": "purple",
            "quote": "沈砚推开门，灯芯爆了一下",
            "reason": "与场景情绪无关的比喻",
            "suggestion": "删掉这句"
        }),
    ]);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(CLEAN_DRAFT),
            reply,
            Round::Text(REWRITE_DRAFT),
            review_pass(),
        ]),
    };

    offer_and_choose(&ctx, &gateways, &run_id);
    let run = advance(&ctx, &gateways, &run_id);

    assert_eq!(run.state, RunState::Finished, "重写干净后入稿完成");
    // 请求顺序：Agent 发梗概 → Agent 写拍 → 出文 → 审核 → 重写 → 审核。
    let requests = gateways.gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 6);
    let rewrite_user = &requests[4].messages[1].content;
    assert!(rewrite_user.contains("【上一稿】"), "重写请求带上一稿");
    assert!(rewrite_user.contains("改成松开了钥匙"), "第一条 suggestion 在重写请求里");
    assert!(rewrite_user.contains("删掉这句"), "第二条 suggestion 在重写请求里");
    assert!(rewrite_user.contains("【审核意见】"));
    // 第一次审核的日志带两条问题与 fail。
    let first_review = run
        .log
        .iter()
        .find(|entry| entry.kind == "review")
        .expect("review 日志");
    assert_eq!(first_review.payload["verdict"], "fail");
    assert_eq!(
        first_review.payload["issues"].as_array().expect("问题清单").len(),
        2
    );
    assert_eq!(first_review.payload["codeIssues"].as_array().expect("代码问题").len(), 0);
    // 第二次审核通过并入稿。
    let landed = run
        .log
        .iter()
        .filter(|entry| entry.kind == "landed")
        .count();
    assert_eq!(landed, 1);
    assert!(chapter_content(&ctx, &chapter_id).ends_with(REWRITE_DRAFT));
}

#[test]
fn three_failing_reviews_cap_daily_and_land_auto() {
    let reply = || {
        review_fail(
            "drift",
            "阿七在阴影里点头，灯芯爆了一下",
            "写进了节拍目标之外的事件",
            "删掉阿七的戏份",
        )
    };
    let failing_draft = "沈砚推开门，阿七在阴影里点头，灯芯爆了一下。";

    // 日常档：封顶后停下等作者裁决。
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, qi_id) = setup_entities(&ctx, &book_id);
    // 阿七也在出场人物里，代码检查不拦，只让模型审核拦。
    let run_id = start_daily_run(&ctx, &book_id, &chapter_id, &[shen_id, qi_id]);
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(failing_draft),
            reply(),
            Round::Text(failing_draft),
            reply(),
            Round::Text(failing_draft),
            reply(),
        ]),
    };
    offer_and_choose(&ctx, &gateways, &run_id);
    let run = advance(&ctx, &gateways, &run_id);
    assert_eq!(run.state, RunState::Capped, "连续三轮不通过后封顶");
    assert_eq!(
        run.log
            .iter()
            .filter(|entry| entry.kind == "revise" && entry.beat == 0)
            .count(),
        2,
        "该拍的 revise 条目正好 2 条"
    );
    assert!(chapter_content(&ctx, &chapter_id).is_empty(), "日常档封顶不入稿");

    // 全托档：封顶后照样入稿，landed 带 passedReview: false。
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, qi_id) = setup_entities(&ctx, &book_id);
    setup_card(&ctx, &book_id, &chapter_id, &[shen_id, qi_id], 1);
    let run = ctx
        .start_prose_run(&book_id, &chapter_id, Tier::Auto, None, None, None)
        .expect("启动全托档");
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            write_beat_tool("推门进门"),
            Round::Text(failing_draft),
            reply(),
            Round::Text(failing_draft),
            reply(),
            Round::Text(failing_draft),
            reply(),
            Round::Text("本章完成。"),
        ]),
    };
    let run = advance(&ctx, &gateways, &run.id);
    assert_eq!(run.state, RunState::Finished, "全托封顶后照样入稿");
    let landed = run
        .log
        .iter()
        .rev()
        .find(|entry| entry.kind == "landed")
        .expect("landed 日志");
    assert_eq!(landed.payload["passedReview"], false);
    let issues = landed.payload["issues"].as_array().expect("问题清单");
    assert_eq!(issues[0]["type"], "drift");
    assert!(chapter_content(&ctx, &chapter_id).contains("阿七"));
}

#[test]
fn review_request_context_and_no_previous_draft() {
    let (ctx, book_id, chapter_id) = fixture();
    let (shen_id, _) = setup_entities(&ctx, &book_id);
    let run_id = start_daily_run(&ctx, &book_id, &chapter_id, &[shen_id]);
    let first_draft = "沈砚推开门，灯芯爆了一下。他攥紧钥匙，指节发白。";
    let reply = review_fail(
        "logic",
        "他攥紧钥匙，指节发白",
        "理由",
        "改成松开了钥匙",
    );
    let gateways = SharedGateways {
        gateway: ScriptGateway::new(vec![
            offer_outlines_tool(),
            write_beat_tool("推门进门"),
            Round::Text(first_draft),
            reply,
            Round::Text(REWRITE_DRAFT),
            review_pass(),
        ]),
    };

    offer_and_choose(&ctx, &gateways, &run_id);
    advance(&ctx, &gateways, &run_id);

    let requests = gateways.gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 6);
    // 第一次审核请求：系统消息是审核提示词，用户消息含装配结果与待审核正文。
    let review_request = &requests[3];
    assert!(
        review_request.messages[0].content.contains("审核员"),
        "系统消息是 REVIEW_SYSTEM"
    );
    let review_user = &review_request.messages[1].content;
    assert!(review_user.contains("【本场人物卡】"), "审核请求带人物卡");
    assert!(review_user.contains("【待审核的正文】"), "审核请求带待审核正文");
    assert!(review_user.contains(first_draft), "审核请求里是当前草稿");
    assert!(!review_user.contains("【上一稿】"), "审核请求不带上一稿");
    // 重写后第二次审核请求：只有重写稿，没有第一稿。
    let review_user_2 = &requests[5].messages[1].content;
    assert!(review_user_2.contains(REWRITE_DRAFT), "第二次审核里是重写稿");
    assert!(
        !review_user_2.contains(first_draft),
        "第二次审核请求不包含上一稿的草稿"
    );
}
