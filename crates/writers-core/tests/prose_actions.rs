//! 批次 05 验收：讨论模式工具装配与草稿提取的账目口径。
//!
//! 草稿提取（source_chapter_id = None）与章节提取（Some）走同一条
//! process_extract_batch：原句核对、去重、检验前置完全一致；
//! 差异只在章节锚定的事实起点/来源记空，其余章节锚定类型降级为待确认提案。

use writers_core::commands::codex::writeback::process_extract_batch;
use writers_core::commands::{assemble_discussion_tools, AppContext};
use writers_core::shared::dto::{BookInput, CodexEntityInput, CodexProposalPayload};
use writers_core::store::Store;

fn ctx_in_memory() -> AppContext {
    AppContext::from_parts(
        Store::open_in_memory().expect("内存库初始化"),
        std::sync::Arc::new(writers_core::llm::secrets::MemorySecretStore::default()),
        std::env::temp_dir(),
    )
}

/// 同一段正文，两个独立库：一个当章节正文提取，一个当草稿提取。
fn fixtures() -> (AppContext, AppContext, String, String, String) {
    let chapter_ctx = ctx_in_memory();
    let draft_ctx = ctx_in_memory();
    let book_input = BookInput {
        id: None,
        title: "长夜将明".to_string(),
        subtitle: None,
        synopsis: None,
    };
    let book_a = chapter_ctx.create_book(book_input.clone()).expect("建书 A");
    let book_b = draft_ctx.create_book(book_input).expect("建书 B");
    let chapter = chapter_ctx
        .create_chapter(&book_a.id, Some("雪夜来客".to_string()))
        .expect("建章节");
    for (ctx, book_id) in [(&chapter_ctx, &book_a.id), (&draft_ctx, &book_b.id)] {
        ctx.save_codex_entity(
            book_id,
            CodexEntityInput {
                id: None,
                category: "character".to_string(),
                name: "沈砚".to_string(),
                aliases: vec![],
                summary: Some("主角".to_string()),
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
    (
        chapter_ctx,
        draft_ctx,
        book_a.id,
        book_b.id,
        chapter.id,
    )
}

/// 提取输入：一条全书级事实、一条实体状态推进、一个新实体提案。
fn proposals() -> Vec<(CodexProposalPayload, String)> {
    vec![
        (
            CodexProposalPayload::Fact {
                entity_name: String::new(),
                text: "青铜钥匙可以打开城门".to_string(),
                facet: String::new(),
                slot: None,
                from_chapter: 0,
                evidence: "青铜钥匙按进掌心".to_string(),
            },
            "青铜钥匙按进掌心".to_string(),
        ),
        (
            CodexProposalPayload::State {
                entity_name: "沈砚".to_string(),
                key: "location".to_string(),
                value: "雪夜城门".to_string(),
                from_chapter: 0,
                evidence: "城门在他身后缓缓合上".to_string(),
            },
            "城门在他身后缓缓合上".to_string(),
        ),
        (
            CodexProposalPayload::Entity {
                category: "item".to_string(),
                name: "青铜钥匙".to_string(),
                aliases: vec![],
                summary: "打开城门的钥匙".to_string(),
                bio: String::new(),
                chapter: 0,
            },
            "青铜钥匙按进掌心".to_string(),
        ),
    ]
}

#[test]
fn discussion_mode_assembles_rewrite_and_read_tools() {
    let store = Store::open_in_memory().expect("内存库初始化");
    let tools = assemble_discussion_tools(std::sync::Arc::new(store), "", "b1", 1);
    let names: Vec<&str> = tools.iter().map(|tool| tool.name()).collect();
    for expected in ["rewrite_text", "search_facts", "grep_text", "read_text"] {
        assert!(names.contains(&expected), "讨论模式应装配 {expected}");
    }
    assert!(
        !names.contains(&"continue_writing"),
        "续写工具已被流水线取代，不应再装配"
    );
    for proposal in ["propose_codex", "edit_codex", "delete_codex"] {
        assert!(!names.contains(&proposal), "讨论模式不应装配提案工具");
    }
}

#[test]
fn draft_extraction_keeps_validations_and_anchors_facts_empty() {
    let (chapter_ctx, draft_ctx, book_a, book_b, chapter_id) = fixtures();
    let items = proposals();
    let content = "沈砚把青铜钥匙按进掌心，雪夜的城门在他身后缓缓合上。";

    // 章节提取：事实与状态都锚定本章，直接入账；新实体留待确认。
    let chapter_outcome = chapter_ctx
        .store()
        .with_conn(|conn| {
            process_extract_batch(conn, &book_a, Some(&chapter_id), content, items.clone())
        })
        .expect("章节提取批次执行");
    assert_eq!(chapter_outcome.posted, 2, "事实与状态应入账");
    assert_eq!(chapter_outcome.pending.len(), 1, "新实体应留待确认");
    assert_eq!(chapter_outcome.dropped, 0);

    // 草稿提取：同一批提案、同一份文字。事实照常入账但起点与来源章节记空；
    // 状态推进没有来源章，降级为待确认提案；原句核对、去重口径不变。
    let draft_outcome = draft_ctx
        .store()
        .with_conn(|conn| process_extract_batch(conn, &book_b, None, content, items.clone()))
        .expect("草稿提取批次执行");
    assert_eq!(draft_outcome.posted, 1, "只有事实直接入账");
    assert_eq!(draft_outcome.pending.len(), 2, "状态与新实体都留待确认");
    assert_eq!(draft_outcome.dropped, 0, "原句核对与去重口径不变");

    // 两条入账事实只差章节锚点：章节版锚定本章，草稿版起点与来源为空。
    let chapter_fact = chapter_ctx
        .store()
        .with_conn(|conn| Ok(writers_core::store::codex::list_facts(conn, &book_a)?))
        .expect("查章节事实");
    let draft_fact = draft_ctx
        .store()
        .with_conn(|conn| Ok(writers_core::store::codex::list_facts(conn, &book_b)?))
        .expect("查草稿事实");
    assert_eq!(chapter_fact.len(), 1);
    assert_eq!(draft_fact.len(), 1);
    assert_eq!(chapter_fact[0].from_chapter_id.as_deref(), Some(chapter_id.as_str()));
    assert_eq!(chapter_fact[0].source_chapter_id.as_deref(), Some(chapter_id.as_str()));
    assert_eq!(draft_fact[0].from_chapter_id, None, "草稿提取的起点应记空");
    assert_eq!(draft_fact[0].source_chapter_id, None, "草稿提取的来源章节应记空");
    assert_eq!(chapter_fact[0].text, draft_fact[0].text, "事实内容一致");
}

#[test]
fn draft_extraction_drops_unverifiable_evidence_like_chapter_extraction() {
    let (chapter_ctx, draft_ctx, book_a, book_b, chapter_id) = fixtures();
    // 原句不存在于来源文本：两条路径同样丢弃。
    let items = vec![(
        CodexProposalPayload::Fact {
            entity_name: String::new(),
            text: "钥匙会发光".to_string(),
            facet: String::new(),
            slot: None,
            from_chapter: 0,
            evidence: "钥匙散发出蓝光".to_string(),
        },
        "钥匙散发出蓝光".to_string(),
    )];
    let chapter_outcome = chapter_ctx
        .store()
        .with_conn(|conn| {
            process_extract_batch(
                conn,
                &book_a,
                Some(&chapter_id),
                "沈砚把青铜钥匙按进掌心。",
                items.clone(),
            )
        })
        .expect("章节提取批次执行");
    let draft_outcome = draft_ctx
        .store()
        .with_conn(|conn| {
            process_extract_batch(conn, &book_b, None, "沈砚把青铜钥匙按进掌心。", items)
        })
        .expect("草稿提取批次执行");
    assert_eq!(chapter_outcome.dropped, 1, "章节提取应丢弃");
    assert_eq!(chapter_outcome.posted, 0);
    assert_eq!(draft_outcome.dropped, 1, "草稿提取同样丢弃");
    assert_eq!(draft_outcome.posted, 0);
}
