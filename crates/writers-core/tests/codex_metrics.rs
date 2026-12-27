//! 实测验证（08 阶段）测试：维护耗时埋点、按章聚合、指标统计口径。

use writers_core::commands::AppContext;
use writers_core::shared::dto::*;
use writers_core::store::Store;
use writers_core::store::codex::ledger::{self, LedgerRecord};

fn now() -> &'static str {
    "2026-01-01T00:00:00Z"
}

/// 建书（自带一章空白章节）+ 再建一章；返回 (ctx, book_id, ch1_id, ch2_id)。
fn fixture() -> (AppContext, String, String, String) {
    let ctx = AppContext::from_parts(
        Store::open_in_memory().expect("内存库初始化"),
        std::sync::Arc::new(writers_core::llm::secrets::MemorySecretStore::default()),
        std::env::temp_dir(),
    );
    let book = ctx
        .create_book(BookInput {
            id: None,
            title: "长夜将明".to_string(),
            subtitle: None,
            synopsis: None,
        })
        .expect("建书");
    let ch1 = ctx
        .chapters(&book.id)
        .expect("列章")
        .into_iter()
        .next()
        .expect("建书自带第 1 章");
    let ch2 = ctx
        .create_chapter(&book.id, Some("第2章".to_string()))
        .expect("建章2");
    (ctx, book.id, ch1.id, ch2.id)
}

fn log_row(
    ctx: &AppContext,
    book_id: &str,
    chapter_id: Option<&str>,
    surface: &str,
    seconds: i64,
) {
    ctx.codex_log_maintenance(book_id, chapter_id, surface, seconds)
        .expect("写埋点");
}

const CH1_TEXT: &str = "沈砚在旧宅的阁楼里找到了那柄青铜短剑。\n他把短剑揣进怀里，转身下了阁楼。";

/// 给章节写正文（原句核对依赖定稿正文）。
fn set_content(ctx: &AppContext, chapter_id: &str, content: &str) {
    ctx.store()
        .with_conn(|conn| {
            writers_core::store::chapter::update(
                conn,
                chapter_id,
                Some(content),
                None,
                None,
                None,
                now(),
            )?;
            Ok(())
        })
        .expect("写正文");
}

fn insert_ledger(ctx: &AppContext, book_id: &str, chapter_id: &str, status: &str) {
    ctx.store()
        .with_conn(|conn| {
            ledger::insert_ledger(
                conn,
                &LedgerRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    chapter_id: Some(chapter_id.to_string()),
                    proposal_id: None,
                    kind: "fact".to_string(),
                    summary: "测试入账".to_string(),
                    payload: "{}".to_string(),
                    reverse: "[]".to_string(),
                    status: status.to_string(),
                    created_at: now().to_string(),
                    updated_at: now().to_string(),
                },
            )
        })
        .expect("写入账");
}

// ---------- 埋点写入 ----------

#[test]
fn maintenance_rejects_unknown_surface() {
    let (ctx, book_id, _, _) = fixture();
    let err = ctx
        .codex_log_maintenance(&book_id, None, "other", 30)
        .expect_err("未知分项应报错");
    assert!(err.to_string().contains("维护分项"));
}

#[test]
fn maintenance_rejects_nonpositive_seconds_and_foreign_chapter() {
    let (ctx, book_id, ch1, _) = fixture();
    // 非正秒数：静默忽略，不产生记录。
    ctx.codex_log_maintenance(&book_id, Some(&ch1), "proposal", 0)
        .expect("0 秒忽略");
    ctx.codex_log_maintenance(&book_id, Some(&ch1), "proposal", -5)
        .expect("负秒忽略");
    // 章节不属于这本书：报错。同库建第二本书，拿它自带章节冒充跨书章节。
    let other_book = ctx
        .create_book(BookInput {
            id: None,
            title: "另一本".to_string(),
            subtitle: None,
            synopsis: None,
        })
        .expect("建书2");
    let other_chapter = ctx
        .chapters(&other_book.id)
        .expect("列章2")
        .into_iter()
        .next()
        .expect("书2自带章节");
    let err = ctx
        .codex_log_maintenance(&book_id, Some(&other_chapter.id), "proposal", 30)
        .expect_err("跨书章节应报错");
    assert!(err.to_string().contains("不属于"));
}

// ---------- 按章聚合 ----------

#[test]
fn maintenance_rows_aggregate_by_chapter_and_surface() {
    let (ctx, book_id, ch1, ch2) = fixture();
    log_row(&ctx, &book_id, Some(&ch1), "proposal", 60);
    log_row(&ctx, &book_id, Some(&ch1), "proposal", 30);
    log_row(&ctx, &book_id, Some(&ch1), "plan", 45);
    log_row(&ctx, &book_id, Some(&ch2), "timeline", 20);
    log_row(&ctx, &book_id, Some(&ch2), "style", 90);
    // 无章节归属（文风页未选章）也单独成行。
    log_row(&ctx, &book_id, None, "style", 15);

    let metrics = ctx.codex_metrics(&book_id).expect("指标");
    let rows = &metrics.maintenance;
    assert_eq!(rows.len(), 3, "两章 + 一条无归属");

    let ch1_row = rows.iter().find(|r| r.chapter_id == ch1).expect("章1行");
    assert_eq!(ch1_row.chapter_no, 1);
    assert_eq!(ch1_row.proposal_secs, 90);
    assert_eq!(ch1_row.plan_secs, 45);
    assert_eq!(ch1_row.timeline_secs, 0);
    assert_eq!(ch1_row.total_secs, 135);

    let ch2_row = rows.iter().find(|r| r.chapter_id == ch2).expect("章2行");
    assert_eq!(ch2_row.chapter_no, 2);
    assert_eq!(ch2_row.timeline_secs, 20);
    assert_eq!(ch2_row.style_secs, 90);

    let orphan = rows.iter().find(|r| r.chapter_id.is_empty()).expect("无归属行");
    assert_eq!(orphan.chapter_no, 0);
    assert_eq!(orphan.style_secs, 15);
}

// ---------- 次指标口径 ----------

#[test]
fn metrics_rates_use_ledger_and_extract_proposals() {
    let (ctx, book_id, ch1, _) = fixture();
    // 自动入账：3 条 posted、1 条 kept、2 条 undone。
    for _ in 0..3 {
        insert_ledger(&ctx, &book_id, &ch1, "posted");
    }
    insert_ledger(&ctx, &book_id, &ch1, "kept");
    insert_ledger(&ctx, &book_id, &ch1, "undone");
    insert_ledger(&ctx, &book_id, &ch1, "undone");
    // 抽取产生的待确认 1 条（新实体走 process_extract_batch 降级入队）。
    set_content(&ctx, &ch1, CH1_TEXT);
    ctx.store()
        .with_conn(|conn| {
            writers_core::commands::codex::writeback::process_extract_batch(
                conn,
                &book_id,
                Some(&ch1),
                CH1_TEXT,
                vec![(
                    CodexProposalPayload::Entity {
                        name: "新角色".to_string(),
                        category: "character".to_string(),
                        summary: "抽取降级的待确认实体".to_string(),
                        aliases: vec![],
                        bio: String::new(),
                        chapter: 1,
                    },
                    "他把短剑揣进怀里".to_string(),
                )],
            )
        })
        .expect("抽取批次");
    // 手动来源的待确认 1 条（store 直写）。
    ctx.store()
        .with_conn(|conn| {
            writers_core::store::codex::insert_proposal(
                conn,
                &writers_core::store::codex::ProposalRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.clone(),
                    payload: serde_json::to_string(&CodexProposalPayload::Entity {
                        name: "手动角色".to_string(),
                        category: "character".to_string(),
                        summary: String::new(),
                        aliases: vec![],
                        bio: String::new(),
                        chapter: 0,
                    })
                    .expect("序列化"),
                    evidence: String::new(),
                    duplicate_of: None,
                    status: "pending".to_string(),
                    source: "manual".to_string(),
                    dedup_key: None,
                    created_at: now().to_string(),
                    updated_at: now().to_string(),
                },
            )
        })
        .expect("写提案");

    let metrics = ctx.codex_metrics(&book_id).expect("指标");
    assert_eq!(metrics.posted_total, 4, "posted + kept");
    assert_eq!(metrics.undone_total, 2);
    assert_eq!(metrics.pending_extract, 1);
    assert_eq!(metrics.inbox_backlog, 2, "全部待确认提案");
    // 自动入账率 = 4 / (4 + 1) = 0.8
    assert!((metrics.auto_post_rate - 0.8).abs() < 1e-9);
    // 撤销率 = 2 / (4 + 2) = 1/3
    assert!((metrics.undo_rate - 1.0 / 3.0).abs() < 1e-9);
}

#[test]
fn metrics_empty_book_is_all_zero() {
    let (ctx, book_id, _, _) = fixture();
    let metrics = ctx.codex_metrics(&book_id).expect("指标");
    assert_eq!(metrics.posted_total, 0);
    assert_eq!(metrics.auto_post_rate, 0.0);
    assert_eq!(metrics.undo_rate, 0.0);
    assert_eq!(metrics.inbox_backlog, 0);
    assert!(metrics.maintenance.is_empty());
}
