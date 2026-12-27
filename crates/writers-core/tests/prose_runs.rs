//! 02 阶段流水线运行测试：存储回读、决策日志、推进互斥、取消与打样查询。

use serde_json::json;
use writers_core::commands::prose::{self, is_terminal, RunState, Tier};
use writers_core::commands::AppContext;
use writers_core::shared::dto::{BookInput, ProseRunDto};
use writers_core::store::prose_run::{self, ProseRunRecord};
use writers_core::store::Store;

fn ctx_in_memory() -> AppContext {
    AppContext::from_parts(
        Store::open_in_memory().expect("内存库初始化"),
        std::sync::Arc::new(writers_core::llm::secrets::MemorySecretStore::default()),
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

fn record(
    id: &str,
    book_id: &str,
    chapter_id: &str,
    tier: &str,
    state: &str,
    created_at: &str,
) -> ProseRunRecord {
    ProseRunRecord {
        id: id.to_string(),
        book_id: book_id.to_string(),
        chapter_id: chapter_id.to_string(),
        tier: tier.to_string(),
        state: state.to_string(),
        beat_index: 1,
        card_snapshot: r#"{"beats":[{"goal":"进门"},{"goal":"对峙"}]}"#.to_string(),
        sample_text: None,
        last_inserted_text: Some("他推开了那扇门。".to_string()),
        log: "[]".to_string(),
        agent_messages: "[]".to_string(),
        created_at: created_at.to_string(),
        updated_at: created_at.to_string(),
    }
}

fn insert_ok(ctx: &AppContext, record: &ProseRunRecord) {
    ctx.store()
        .with_conn(|conn| prose_run::insert_prose_run(conn, record))
        .expect("插入运行");
}

#[test]
fn insert_find_roundtrip_and_open_list() {
    let (ctx, book_id, chapter_id) = fixture();
    let record = record("run-1", &book_id, &chapter_id, "daily", "drafting", "2026-01-01T00:00:00Z");
    insert_ok(&ctx, &record);

    let found = ctx
        .store()
        .with_conn(|conn| prose_run::find_prose_run(conn, "run-1"))
        .expect("查询运行")
        .expect("run-1 存在");
    assert_eq!(found.book_id, record.book_id);
    assert_eq!(found.chapter_id, record.chapter_id);
    assert_eq!(found.tier, "daily");
    assert_eq!(found.state, "drafting");
    assert_eq!(found.beat_index, 1);
    assert_eq!(found.card_snapshot, record.card_snapshot);
    assert_eq!(found.sample_text, None);
    assert_eq!(
        found.last_inserted_text.as_deref(),
        Some("他推开了那扇门。")
    );
    assert_eq!(found.log, "[]");
    assert_eq!(found.created_at, record.created_at);
    assert_eq!(found.updated_at, record.updated_at);

    // 未到终态：能查到；改成 finished 后 list_open 查不到，但全量列表仍在。
    let open = ctx
        .store()
        .with_conn(|conn| prose_run::list_open_prose_runs(conn, &chapter_id))
        .expect("列未结束运行");
    assert_eq!(open.len(), 1);
    let mut finished = found;
    finished.state = "finished".to_string();
    ctx.store()
        .with_conn(|conn| prose_run::update_prose_run(conn, &finished))
        .expect("改终态");
    let open = ctx
        .store()
        .with_conn(|conn| prose_run::list_open_prose_runs(conn, &chapter_id))
        .expect("列未结束运行");
    assert!(open.is_empty());
    let all = ctx.list_prose_runs(&chapter_id).expect("列全部运行");
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].state, RunState::Finished);
}

#[test]
fn to_dto_exposes_beat_count_and_tier() {
    let (ctx, book_id, chapter_id) = fixture();
    let record = record("run-1", &book_id, &chapter_id, "lazy", "awaiting_card", "2026-01-01T00:00:00Z");
    insert_ok(&ctx, &record);
    let dto: ProseRunDto = ctx.get_prose_run("run-1").expect("读运行");
    assert_eq!(dto.tier, Tier::Lazy);
    assert_eq!(dto.state, RunState::AwaitingCard);
    assert_eq!(dto.beat_index, 1);
    assert_eq!(dto.beat_count, 2);
    assert!(dto.log.is_empty());
    assert!(ctx.get_prose_run("missing").is_err());
}

#[test]
fn append_log_sequences_and_queries() {
    let (_, book_id, chapter_id) = fixture();
    let mut record = record("run-1", &book_id, &chapter_id, "daily", "drafting", "2026-01-01T00:00:00Z");
    prose::append_log(&mut record, "outlines", 1, json!({ "picked": 0 }));
    prose::append_log(&mut record, "draft", 1, json!({ "chars": 120 }));
    prose::append_log(&mut record, "revise", 1, json!({ "note": "改开头" }));
    let log = serde_json::from_str::<Vec<prose::LogEntry>>(&record.log).expect("日志是合法 JSON");
    assert_eq!(log.len(), 3);
    assert_eq!(log[0].seq, 1);
    assert_eq!(log[1].seq, 2);
    assert_eq!(log[2].seq, 3);

    let last = prose::last_entry(&record, "revise", 1).expect("最近一条 revise");
    assert_eq!(last.seq, 3);
    assert!(prose::last_entry(&record, "review", 1).is_none());
    assert_eq!(prose::revise_count(&record, 1), 1);
    assert_eq!(prose::revise_count(&record, 2), 0);

    // reset 之后从该条起重数。
    prose::append_log(&mut record, "revise", 1, json!({ "reset": true }));
    prose::append_log(&mut record, "revise", 1, json!({}));
    assert_eq!(prose::revise_count(&record, 1), 2);
}

#[test]
fn prose_run_mutex_acquire_release() {
    let ctx = ctx_in_memory();
    assert!(ctx.prose_try_acquire("run-1"));
    assert!(!ctx.prose_try_acquire("run-1"));
    assert!(ctx.prose_try_acquire("run-2"));
    ctx.prose_release("run-1");
    assert!(ctx.prose_try_acquire("run-1"));
}

#[test]
fn cancel_blocks_running_run_and_touches_terminal() {
    let (ctx, book_id, chapter_id) = fixture();
    let mut running = record("run-1", &book_id, &chapter_id, "daily", "reviewing", "2026-01-01T00:00:00Z");
    prose::append_log(&mut running, "draft", 1, json!({}));
    insert_ok(&ctx, &running);

    let cancelled = ctx.cancel_prose_run("run-1").expect("取消运行");
    assert_eq!(cancelled.state, RunState::Blocked);
    assert_eq!(cancelled.log.len(), 2);
    let last = cancelled.log.last().expect("blocked 日志");
    assert_eq!(last.kind, "blocked");
    assert_eq!(last.seq, 2);
    assert_eq!(last.payload["reason"], "用户取消");

    // 落库后已是终态：再取消不改动任何字段。
    let stored = ctx
        .store()
        .with_conn(|conn| prose_run::find_prose_run(conn, "run-1"))
        .expect("查询运行")
        .expect("run-1 存在");
    let again = ctx.cancel_prose_run("run-1").expect("二次取消");
    assert_eq!(again.state, RunState::Blocked);
    let stored_log = serde_json::from_str::<Vec<prose::LogEntry>>(&stored.log).expect("日志 JSON");
    assert_eq!(again.log.len(), stored_log.len());

    // Finished 的运行取消后不改动任何字段。
    let mut finished = record("run-2", &book_id, &chapter_id, "auto", "finished", "2026-01-02T00:00:00Z");
    prose::append_log(&mut finished, "landed", 1, json!({}));
    insert_ok(&ctx, &finished);
    let before = ctx.get_prose_run("run-2").expect("读运行");
    let after = ctx.cancel_prose_run("run-2").expect("取消终态运行");
    assert_eq!(after.state, RunState::Finished);
    assert_eq!(after.log.len(), before.log.len());
    assert!(is_terminal(RunState::Finished));
    assert!(is_terminal(RunState::Blocked));
    assert!(!is_terminal(RunState::Drafting));
}

#[test]
fn latest_sample_prefers_daily_runs() {
    let (ctx, book_id, chapter_id) = fixture();
    // 只有偷懒档运行带打样：不算数。
    let mut lazy = record("run-lazy", &book_id, &chapter_id, "lazy", "landed", "2026-01-01T00:00:00Z");
    lazy.sample_text = Some("偷懒档打样。".to_string());
    insert_ok(&ctx, &lazy);
    let sample = ctx
        .store()
        .with_conn(|conn| prose_run::latest_sample(conn, &book_id))
        .expect("查打样");
    assert_eq!(sample, None);

    // 日常档带打样：返回它。
    let mut daily = record("run-daily", &book_id, &chapter_id, "daily", "landed", "2026-01-02T00:00:00Z");
    daily.sample_text = Some("日常档打样。".to_string());
    insert_ok(&ctx, &daily);
    let sample = ctx
        .store()
        .with_conn(|conn| prose_run::latest_sample(conn, &book_id))
        .expect("查打样");
    assert_eq!(sample.as_deref(), Some("日常档打样。"));

    // 更晚的日常档打样覆盖旧的。
    let mut newer = record("run-daily-2", &book_id, &chapter_id, "daily", "landed", "2026-01-03T00:00:00Z");
    newer.sample_text = Some("更新的打样。".to_string());
    insert_ok(&ctx, &newer);
    let sample = ctx
        .store()
        .with_conn(|conn| prose_run::latest_sample(conn, &book_id))
        .expect("查打样");
    assert_eq!(sample.as_deref(), Some("更新的打样。"));

    // 没有打样的日常档不影响结果（record() 默认 sample_text = None）。
    let no_sample = record("run-daily-3", &book_id, &chapter_id, "daily", "landed", "2026-01-04T00:00:00Z");
    insert_ok(&ctx, &no_sample);
    let sample = ctx
        .store()
        .with_conn(|conn| prose_run::latest_sample(conn, &book_id))
        .expect("查打样");
    assert_eq!(sample.as_deref(), Some("更新的打样。"));
}
