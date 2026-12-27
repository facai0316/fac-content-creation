//! 写作循环（05 阶段）测试：原句核对、自动入账与撤销、收件箱分组、
//! 去重与屏蔽、锁定规则、作战图写前检查。

use rusqlite::Connection;
use writers_core::commands::codex::writeback::{
    add_suppressed_key, build_chapter_plan_from_output, is_suppressed, plan_conflicts,
    process_extract_batch, proposal_dedup_key, verify_evidence,
};
use writers_core::commands::AppContext;
use writers_core::shared::dto::*;
use writers_core::shared::error::AppResult;
use writers_core::store::codex;
use writers_core::store::Store;

fn now() -> &'static str {
    "2026-01-01T00:00:00Z"
}

fn ctx_in_memory() -> AppContext {
    AppContext::from_parts(
        Store::open_in_memory().expect("内存库初始化"),
        std::sync::Arc::new(writers_core::llm::secrets::MemorySecretStore::default()),
        std::env::temp_dir(),
    )
}

/// 建书 + 指定数量的章 + 一个主角实体；返回 (ctx, book_id, ch1_id, entity_id)。
fn fixture(chapter_count: usize) -> (AppContext, String, String, String) {
    let ctx = ctx_in_memory();
    let book = ctx
        .create_book(BookInput {
            id: None,
            title: "长夜将明".to_string(),
            subtitle: None,
            synopsis: None,
        })
        .expect("建书");
    for no in 1..=chapter_count {
        ctx.create_chapter(&book.id, Some(format!("第{no}章")))
            .expect("建章");
    }
    let ch1 = ctx
        .chapters(&book.id)
        .expect("列章")
        .into_iter()
        .next()
        .expect("第 1 章");
    let entity = ctx
        .save_codex_entity(
            &book.id,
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
        .expect("建实体");
    (ctx, book.id, ch1.id, entity.id)
}

/// 给章节写正文（chapter::update 直改）。
fn set_content(ctx: &AppContext, chapter_id: &str, content: &str) {
    ctx.store()
        .with_conn(|conn| {
            crate_store_update(conn, chapter_id, content)
        })
        .expect("写正文");
}

fn crate_store_update(conn: &Connection, chapter_id: &str, content: &str) -> AppResult<()> {
    writers_core::store::chapter::update(conn, chapter_id, Some(content), None, None, None, now())?;
    Ok(())
}

const CH1_TEXT: &str = "沈砚在旧宅的阁楼里找到了那柄青铜短剑。\n他把短剑揣进怀里，转身下了阁楼。\n旧宅外落着小雨，沈砚回头看了一眼，把门锁上。";

fn fact_payload(text: &str, slot: Option<&str>) -> CodexProposalPayload {
    CodexProposalPayload::Fact {
        entity_name: "沈砚".to_string(),
        text: text.to_string(),
        facet: "detail".to_string(),
        slot: slot.map(str::to_string),
        from_chapter: 1,
        evidence: CH1_TEXT.chars().take(20).collect(),
    }
}

// ---------- 原句核对 ----------

#[test]
fn evidence_verification() {
    // 原句在正文里（含空白差异）→ 通过。
    assert!(verify_evidence("旧宅的阁楼里\n找到了那柄", CH1_TEXT));
    // 原句被改写，正文里没有 → 丢弃。
    assert!(!verify_evidence("沈砚在阁楼里发现了一把长刀", CH1_TEXT));
    // 少于 8 字 → 丢弃。
    assert!(!verify_evidence("旧宅阁楼", CH1_TEXT));
    // 空证据 → 丢弃。
    assert!(!verify_evidence("  ", CH1_TEXT));
}

// ---------- 自动入账 ----------

#[test]
fn extract_batch_auto_posts_and_pends() {
    let (ctx, book_id, ch1_id, entity_id) = fixture(2);
    set_content(&ctx, &ch1_id, CH1_TEXT);

    // 同一 slot 的旧身份事实：第 1 章前生效的「高中生」。
    ctx.store()
        .with_conn(|conn| {
            codex::insert_fact(
                conn,
                &codex::FactRecord {
                    id: "fact_old".to_string(),
                    book_id: book_id.clone(),
                    entity_id: Some(entity_id.clone()),
                    text: "身份：高中生".to_string(),
                    facet: "identity".to_string(),
                    slot: Some("identity".to_string()),
                    limits: None,
                    from_chapter_id: None,
                    to_chapter_id: None,
                    source_chapter_id: None,
                    evidence: String::new(),
                    origin: "manual".to_string(),
                    locked: false,
                    is_pinned: false,
                    created_at: now().to_string(),
                    updated_at: now().to_string(),
                },
            )
        })
        .expect("建旧身份事实");

    let items = vec![
        // 状态推进：身份换成大学生（自动入账，旧记录自动关闭）。
        (
            CodexProposalPayload::Fact {
                entity_name: "沈砚".to_string(),
                text: "身份：大学生".to_string(),
                facet: "identity".to_string(),
                slot: Some("identity".to_string()),
                from_chapter: 1,
                evidence: "沈砚在旧宅的阁楼里".to_string(),
            },
            "沈砚在旧宅的阁楼里".to_string(),
        ),
        // 新实体：进待确认（例外三类之一）。
        (
            CodexProposalPayload::Entity {
                category: "item".to_string(),
                name: "青铜短剑".to_string(),
                aliases: vec![],
                summary: "旧宅阁楼里找到的短剑".to_string(),
                bio: String::new(),
                chapter: 1,
            },
            "旧宅的阁楼里找到了那柄青铜短剑".to_string(),
        ),
        // 原句被改写：丢弃。
        (
            fact_payload("沈砚捡到了一把长刀", None),
            "沈砚捡到了一把长刀".to_string(),
        ),
        // 章摘要与时间线：自动入账。
        (
            CodexProposalPayload::Summary {
                chapter: 1,
                summary: "沈砚在旧宅阁楼找到青铜短剑并离开。".to_string(),
                ending_mood: "压抑".to_string(),
                threads_touched: vec![],
                evidence: "沈砚在旧宅的阁楼里找到了那柄青铜短剑".to_string(),
            },
            "沈砚在旧宅的阁楼里找到了那柄青铜短剑".to_string(),
        ),
        (
            CodexProposalPayload::Timeline {
                chapter: 1,
                story_time: "第三日清晨".to_string(),
                events: vec!["取得青铜短剑".to_string()],
                outcome: "沈砚离开旧宅".to_string(),
                evidence: "旧宅外落着小雨，沈砚回头看了一眼".to_string(),
            },
            "旧宅外落着小雨，沈砚回头看了一眼".to_string(),
        ),
    ];

    let outcome = ctx
        .store()
        .with_conn(|conn| process_extract_batch(conn, &book_id, Some(&ch1_id), CH1_TEXT, items))
        .expect("批次处理");
    assert_eq!(outcome.posted, 3, "事实/摘要/时间线自动入账");
    assert_eq!(outcome.dropped, 1, "原句不符的丢弃");
    assert_eq!(outcome.pending.len(), 1, "新实体进待确认");

    // 新增类不在待确认队列，摘要与时间线已入正式表。
    let pending = ctx.codex_proposals(&book_id).expect("列提案");
    assert_eq!(pending.len(), 1);
    assert!(matches!(pending[0].payload, CodexProposalPayload::Entity { .. }));

    let summaries = ctx
        .store()
        .with_conn(|conn| codex::find_chapter_summary(conn, &ch1_id))
        .expect("查摘要");
    assert!(summaries.is_some(), "章摘要已入账");
    let timelines = ctx
        .store()
        .with_conn(|conn| codex::find_timeline(conn, &ch1_id))
        .expect("查时间线");
    assert!(timelines.is_some(), "时间线已入账");

    // 「身份：大学生」自动入账后，第 1 章装配里「身份：高中生」不再出现。
    let valid = ctx
        .store()
        .with_conn(|conn| codex::list_facts_valid_at(conn, &book_id, &ch1_id))
        .expect("装配有效事实");
    let texts: Vec<&str> = valid.iter().map(|fact| fact.text.as_str()).collect();
    assert!(texts.contains(&"身份：大学生"), "新身份生效：{texts:?}");
    assert!(!texts.contains(&"身份：高中生"), "旧身份已关闭：{texts:?}");

    // 收件箱记录本章自动入账。
    let groups = ctx.codex_inbox(&book_id).expect("收件箱");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].entries.len(), 3);
    assert!(!groups[0].stale);
}

#[test]
fn repeated_extract_is_idempotent() {
    let (ctx, book_id, ch1_id, _) = fixture(1);
    set_content(&ctx, &ch1_id, CH1_TEXT);
    let make_items = || {
        vec![
            (
                fact_payload("沈砚把短剑揣进怀里", None),
                "他把短剑揣进怀里".to_string(),
            ),
            (
                CodexProposalPayload::Summary {
                    chapter: 1,
                    summary: "沈砚取得短剑离开旧宅。".to_string(),
                    ending_mood: "压抑".to_string(),
                    threads_touched: vec![],
                    evidence: "沈砚在旧宅的阁楼里找到了那柄青铜短剑".to_string(),
                },
                "沈砚在旧宅的阁楼里找到了那柄青铜短剑".to_string(),
            ),
        ]
    };

    let first = ctx
        .store()
        .with_conn(|conn| process_extract_batch(conn, &book_id, Some(&ch1_id), CH1_TEXT, make_items()))
        .expect("第一次抽取");
    assert_eq!(first.posted, 2);
    let second = ctx
        .store()
        .with_conn(|conn| process_extract_batch(conn, &book_id, Some(&ch1_id), CH1_TEXT, make_items()))
        .expect("重复抽取");
    assert_eq!(second.posted, 0, "重复抽取不再入账");
    assert_eq!(second.dropped, 2, "全部按去重丢弃");

    let groups = ctx.codex_inbox(&book_id).expect("收件箱");
    assert_eq!(groups[0].entries.len(), 2, "入账记录数量不变");
}

// ---------- 撤销 ----------

#[test]
fn undo_restores_previous_state() {
    let (ctx, book_id, ch1_id, entity_id) = fixture(1);
    set_content(&ctx, &ch1_id, CH1_TEXT);
    ctx.store()
        .with_conn(|conn| {
            codex::insert_fact(
                conn,
                &codex::FactRecord {
                    id: "fact_old".to_string(),
                    book_id: book_id.clone(),
                    entity_id: Some(entity_id.clone()),
                    text: "身份：高中生".to_string(),
                    facet: "identity".to_string(),
                    slot: Some("identity".to_string()),
                    limits: None,
                    from_chapter_id: None,
                    to_chapter_id: None,
                    source_chapter_id: None,
                    evidence: String::new(),
                    origin: "manual".to_string(),
                    locked: false,
                    is_pinned: false,
                    created_at: now().to_string(),
                    updated_at: now().to_string(),
                },
            )
        })
        .expect("建旧身份事实");

    let items = vec![(
        CodexProposalPayload::Fact {
            entity_name: "沈砚".to_string(),
            text: "身份：大学生".to_string(),
            facet: "identity".to_string(),
            slot: Some("identity".to_string()),
            from_chapter: 1,
            evidence: "沈砚在旧宅的阁楼里".to_string(),
        },
        "沈砚在旧宅的阁楼里".to_string(),
    )];
    let outcome = ctx
        .store()
        .with_conn(|conn| process_extract_batch(conn, &book_id, Some(&ch1_id), CH1_TEXT, items))
        .expect("入账");
    assert_eq!(outcome.posted, 1);

    // 撤销：恢复撤销前的装配状态。
    let entry_id = {
        let groups = ctx.codex_inbox(&book_id).expect("收件箱");
        groups[0].entries[0].id.clone()
    };
    ctx.undo_codex_ledger(&entry_id).expect("撤销");

    let valid = ctx
        .store()
        .with_conn(|conn| codex::list_facts_valid_at(conn, &book_id, &ch1_id))
        .expect("装配有效事实");
    let texts: Vec<&str> = valid.iter().map(|fact| fact.text.as_str()).collect();
    assert!(texts.contains(&"身份：高中生"), "旧身份恢复：{texts:?}");
    assert!(!texts.contains(&"身份：大学生"), "新身份已撤销：{texts:?}");
}

// ---------- 收件箱分组与断更清账 ----------

#[test]
fn inbox_groups_by_chapter_and_flags_stale() {
    let (ctx, book_id, _, _) = fixture(21);
    // ch1 入账一条，ch15 入账一条。
    for (chapter_no, _) in [(1usize, 0), (15, 0)] {
        let chapter_id = ctx
            .chapters(&book_id)
            .expect("列章")
            .into_iter()
            .nth(chapter_no - 1)
            .expect("章")
            .id;
        ctx.store()
            .with_conn(|conn| {
                writers_core::store::codex::ledger::insert_ledger(
                    conn,
                    &writers_core::store::codex::ledger::LedgerRecord {
                        id: uuid::Uuid::new_v4().to_string(),
                        book_id: book_id.clone(),
                        chapter_id: Some(chapter_id),
                        proposal_id: None,
                        kind: "fact".to_string(),
                        summary: "测试入账".to_string(),
                        payload: String::new(),
                        reverse: "[]".to_string(),
                        status: "posted".to_string(),
                        created_at: now().to_string(),
                        updated_at: now().to_string(),
                    },
                )
            })
            .expect("造入账记录");
    }
    let groups = ctx.codex_inbox(&book_id).expect("收件箱");
    assert_eq!(groups.len(), 2, "按章分组");
    // 第 21 章最新：第 1 章 20 章未处理 → 待查；第 15 章 6 章 → 不待查。
    let ch1_group = groups.iter().find(|group| group.chapter_no == 1).expect("第 1 章组");
    assert!(ch1_group.stale, "超过 10 章未处理应标记待查");
    let ch15_group = groups.iter().find(|group| group.chapter_no == 15).expect("第 15 章组");
    assert!(!ch15_group.stale);

    // 整章保留后不再出现在 posted 统计里（kept 仍可见但状态变了）。
    let ch1_id = ch1_group.chapter_id.clone();
    let kept = ctx.keep_codex_chapter(&book_id, &ch1_id).expect("整章保留");
    assert_eq!(kept, 1);
    let groups = ctx.codex_inbox(&book_id).expect("收件箱");
    let ch1_group = groups.iter().find(|group| group.chapter_no == 1).expect("第 1 章组");
    assert_eq!(ch1_group.entries[0].status, "kept");

    // 整章撤销。
    let undone = ctx.undo_codex_chapter(&book_id, &ch15_group.chapter_id).expect("整章撤销");
    assert_eq!(undone, 1);
}

// ---------- 屏蔽与锁定 ----------

#[test]
fn suppressed_key_drops_proposals() {
    let (ctx, book_id, _, _) = fixture(1);
    let payload = fact_payload("沈砚把短剑揣进怀里", None);
    let key = ctx
        .store()
        .with_conn(|conn| {
            proposal_dedup_key(conn, &book_id, &payload)
        })
        .expect("去重键");
    ctx.store()
        .with_conn(|conn| add_suppressed_key(conn, &book_id, &key))
        .expect("记屏蔽");
    let suppressed = ctx
        .store()
        .with_conn(|conn| is_suppressed(conn, &book_id, &key))
        .expect("查屏蔽");
    assert!(suppressed);

    // 屏蔽后的提案入库直接丢弃（Suppressed）。
    // 注意：不能在 with_conn 闭包里再调 ctx 方法（内层会再取连接锁，死锁）。
    let ch1_id = ctx.chapters(&book_id).expect("列章")[0].id.clone();
    let outcome = ctx
        .store()
        .with_conn(|conn| {
            process_extract_batch(
                conn,
                &book_id,
                Some(&ch1_id),
                CH1_TEXT,
                vec![(
                    payload,
                    "他把短剑揣进怀里".to_string(),
                )],
            )
        })
        .expect("批次处理");
    assert_eq!(outcome.posted, 0);
    assert_eq!(outcome.dropped, 1);
}

#[test]
fn locked_target_rejects_close_proposal() {
    let (ctx, book_id, ch1_id, entity_id) = fixture(1);
    ctx.store()
        .with_conn(|conn| {
            codex::insert_fact(
                conn,
                &codex::FactRecord {
                    id: "fact_locked".to_string(),
                    book_id: book_id.clone(),
                    entity_id: Some(entity_id.clone()),
                    text: "佩一柄青铜短剑".to_string(),
                    facet: "detail".to_string(),
                    slot: None,
                    limits: None,
                    from_chapter_id: None,
                    to_chapter_id: None,
                    source_chapter_id: None,
                    evidence: String::new(),
                    origin: "manual".to_string(),
                    locked: true,
                    is_pinned: false,
                    created_at: now().to_string(),
                    updated_at: now().to_string(),
                },
            )
        })
        .expect("建锁定事实");

    let payload = CodexProposalPayload::FactClose {
        entity_name: "沈砚".to_string(),
        text: "佩一柄青铜短剑".to_string(),
        to_chapter: 1,
        evidence: String::new(),
    };
    // 关闭类提案走抽取批次会被丢弃（锁定拒绝），不进待确认也不入账。
    let outcome = ctx
        .store()
        .with_conn(|conn| {
            process_extract_batch(
                conn,
                &book_id,
                Some(&ch1_id),
                CH1_TEXT,
                vec![(
                    payload,
                    "旧宅的阁楼里找到了那柄青铜短剑".to_string(),
                )],
            )
        })
        .expect("批次处理");
    assert_eq!(outcome.posted, 0);
    assert_eq!(outcome.pending.len(), 0, "锁定目标的关闭提案被拒绝");
    assert_eq!(outcome.dropped, 1);
}

// ---------- 作战图写前检查 ----------

#[test]
fn plan_preflight_conflicts() {
    let (ctx, book_id, ch1_id, entity_id) = fixture(2);
    // 主角已死亡；一条已收口的剧情线。
    ctx.store()
        .with_conn(|conn| {
            let mut entity = codex::find_entity(conn, &entity_id)?.expect("实体");
            entity.status = "dead".to_string();
            entity.updated_at = now().to_string();
            codex::update_entity(conn, &entity)?;
            codex::insert_thread(
                conn,
                &codex::ThreadRecord {
                    id: "thread_done".to_string(),
                    book_id: book_id.clone(),
                    kind: "foreshadow".to_string(),
                    title: "钥匙下落".to_string(),
                    summary: String::new(),
                    parties: "[]".to_string(),
                    planted_chapter_id: Some(ch1_id.clone()),
                    due_chapter_id: None,
                    status: "paid_off".to_string(),
                    last_beat_chapter_id: None,
                    delivered_chapter_id: None,
                    beats: "[]".to_string(),
                    created_at: now().to_string(),
                    updated_at: now().to_string(),
                },
            )
        })
        .expect("造冲突数据");

    let conflicts = ctx
        .store()
        .with_conn(|conn| {
            plan_conflicts(
                conn,
                &book_id,
                &ch1_id,
                &[entity_id.clone()],
                &["thread_done".to_string()],
                &["不存在的人".to_string()],
                &["没这条线".to_string()],
            )
        })
        .expect("写前检查");
    let types: Vec<&str> = conflicts
        .iter()
        .filter_map(|value| value.get("type").and_then(serde_json::Value::as_str))
        .collect();
    assert!(types.contains(&"entity_inactive"), "{types:?}");
    assert!(types.contains(&"thread_closed"), "{types:?}");
    assert!(types.contains(&"unmatched_entity"), "{types:?}");
    assert!(types.contains(&"unmatched_thread"), "{types:?}");
    // 地点与上一章所在地不同不产生 conflict：类型列表里没有 location。
    assert!(!types.iter().any(|kind| kind.contains("location")), "{types:?}");
}

#[test]
fn build_plan_matches_names_and_drops_unmatched() {
    let (ctx, book_id, ch1_id, _) = fixture(2);
    let output = r#"前置噪音{"goal":"找到短剑的来历","cast":["沈砚","不存在的人"],"location":"旧宅","threads":["没这条线"],"endingMood":"压抑"}尾部噪音"#;
    let dto = ctx
        .store()
        .with_conn(|conn| {
            build_chapter_plan_from_output(conn, &book_id, &ch1_id, "查明短剑来历", output)
        })
        .expect("生成作战图");
    assert_eq!(dto.goal, "找到短剑的来历");
    assert_eq!(dto.cast.len(), 1, "匹配不上的实体丢弃");
    assert!(dto.threads.is_empty(), "匹配不上的剧情线丢弃");
    let conflicts: Vec<serde_json::Value> = serde_json::from_str(&dto.conflicts).expect("conflicts");
    let types: Vec<&str> = conflicts
        .iter()
        .filter_map(|value| value.get("type").and_then(serde_json::Value::as_str))
        .collect();
    assert!(types.contains(&"unmatched_entity"), "{types:?}");
    assert!(types.contains(&"unmatched_thread"), "{types:?}");
    assert_eq!(dto.intent, "查明短剑来历");

    // 作者可以改字段（save_codex_chapter_plan 沿用现值）。
    let saved = ctx
        .save_codex_chapter_plan(
            &book_id,
            CodexChapterPlanInput {
                chapter_id: ch1_id.clone(),
                intent: None,
                goal: Some("改为：查明短剑来历与去向".to_string()),
                cast: None,
                location_id: None,
                threads: None,
                ending_mood: None,
                conflicts: None,
                beats: None,
                constraints: None,
            },
        )
        .expect("保存作战图");
    assert_eq!(saved.goal, "改为：查明短剑来历与去向");
    assert_eq!(saved.cast.len(), 1, "未给的字段沿用现值");
}

// ---------- 别名匹配 ----------

#[test]
fn cast_matches_by_alias() {
    let (ctx, book_id, ch1_id, _) = fixture(1);
    let dto = ctx
        .store()
        .with_conn(|conn| {
            build_chapter_plan_from_output(
                conn,
                &book_id,
                &ch1_id,
                "",
                r#"{"goal":"试探","cast":["沈先生"],"location":null,"threads":[],"endingMood":"平静"}"#,
            )
        })
        .expect("生成作战图");
    assert_eq!(dto.cast.len(), 1, "别名也应匹配到实体");
}
