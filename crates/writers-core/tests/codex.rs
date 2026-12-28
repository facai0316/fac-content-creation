//! codex 行为测试：迁移、CRUD、注入装配、提案入库与物化、提取解析。

use writers_core::commands::codex::{
    discard_proposal_record, insert_proposal_record, list_pending_summaries, materialize,
    parse_extract_output, update_proposal_record, InsertOutcome, UpdateOutcome,
};
use writers_core::commands::AppContext;
use writers_core::shared::dto::{
    BookInput, CodexEntityInput, CodexEntryInput, CodexEventInput, CodexProposalDecision,
    CodexProposalPayload, CodexRelationInput,
};
use writers_core::shared::error::AppError;
use writers_core::store::{codex, Store};

/// 提案入库捷径：走 insert_proposal_record（自动提取写回的同一道闸）。
fn submit(
    ctx: &AppContext,
    book_id: &str,
    payload: CodexProposalPayload,
    evidence: &str,
) -> Result<InsertOutcome, AppError> {
    ctx.store().with_conn(|conn| {
        insert_proposal_record(conn, book_id, &payload, evidence, "extract")
    })
}

fn ctx_in_memory() -> AppContext {
    AppContext::from_parts(
        Store::open_in_memory().expect("内存库初始化"),
        std::sync::Arc::new(writers_core::llm::secrets::MemorySecretStore::default()),
        std::env::temp_dir(),
    )
}

/// 建书 + 两个实体（沈砚 / 陈默，别名老陈）+ 一条沈砚-陈默 师徒关系（第 1 章起）。
fn fixture() -> (AppContext, String, String, String) {
    let ctx = ctx_in_memory();
    let book = ctx
        .create_book(BookInput {
            id: None,
            title: "长夜将明".to_string(),
            subtitle: None,
            synopsis: None,
        })
        .expect("建书");
    let shen = ctx
        .save_codex_entity(
            &book.id,
            CodexEntityInput {
                id: None,
                category: "character".to_string(),
                name: "沈砚".to_string(),
                aliases: vec![],
                summary: Some("追查青铜钥匙的主角".to_string()),
                status: None,
                is_pinned: true,
                bio: None,
                image_ref: None,
                prototype: None,
                faction_id: None,
                locked_fields: None,
                last_chapter: None,
            },
        )
        .expect("建沈砚");
    let chen = ctx
        .save_codex_entity(
            &book.id,
            CodexEntityInput {
                id: None,
                category: "character".to_string(),
                name: "陈默".to_string(),
                aliases: vec!["老陈".to_string()],
                summary: Some("雪夜来访的旧友".to_string()),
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
        .expect("建陈默");
    ctx.save_codex_relation(
        &book.id,
        CodexRelationInput {
            id: None,
            from_id: shen.id.clone(),
            to_id: chen.id.clone(),
            relation: "师徒".to_string(),
            kind: "belonging".to_string(),
            note: None,
            from_chapter: Some(1),
            from_chapter_id: None,
            to_chapter_id: None,
            is_secret: false,
        locked: None,
            evidence: None,
        },
    )
    .expect("建关系");
    (ctx, book.id, shen.id, chen.id)
}

#[test]
fn migration_creates_codex_tables() {
    let ctx = ctx_in_memory();
    let count = ctx
        .store()
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'
                   AND name IN ('codex_entity','codex_entry','codex_relation','codex_event','codex_proposal')",
                [],
                |row| row.get::<_, i64>(0),
            )?)
        })
        .expect("查询表数量");
    assert_eq!(count, 5, "codex 五张表应全部创建");
}

#[test]
fn entity_crud_round_trips_aliases() {
    let (ctx, book_id, shen_id, _) = fixture();
    let entities = ctx.codex_entities(&book_id).expect("实体列表");
    assert_eq!(entities.len(), 2);
    let chen = entities.iter().find(|entity| entity.name == "陈默").expect("陈默");
    assert_eq!(chen.aliases, vec!["老陈".to_string()]);
    assert!(chen.summary.contains("旧友"));

    let updated = ctx
        .save_codex_entity(
            &book_id,
            CodexEntityInput {
                id: Some(chen.id.clone()),
                category: "character".to_string(),
                name: "陈默".to_string(),
                aliases: vec!["老陈".to_string(), "陈先生".to_string()],
                summary: Some("改过的简介".to_string()),
                status: Some("dead".to_string()),
                is_pinned: true,
                bio: None,
                image_ref: None,
                prototype: None,
                faction_id: None,
                locked_fields: None,
                last_chapter: None,
            },
        )
        .expect("更新实体");
    assert_eq!(updated.aliases.len(), 2);
    assert_eq!(updated.status, "dead");
    assert!(updated.is_pinned);

    ctx.delete_codex_entity(&shen_id).expect("删除实体");
    assert_eq!(ctx.codex_entities(&book_id).expect("列表").len(), 1);
}

#[test]
fn relation_validity_window_filters_by_chapter() {
    let (ctx, book_id, _, _) = fixture();
    let relations = ctx.codex_relations(&book_id).expect("关系列表");
    assert_eq!(relations.len(), 1);
    assert_eq!(relations[0].from_name, "沈砚");
    assert_eq!(relations[0].to_name, "陈默");
    assert_eq!(relations[0].to_chapter, None);

    // 第 1 章建立、第 11 章关闭的关系。
    ctx.store()
        .with_conn(|conn| codex::close_relation(conn, &relations[0].id, 11, "now"))
        .expect("关闭关系");

    let valid = |chapter| {
        ctx.store()
            .with_conn(|conn| Ok(codex::list_valid_relations(conn, &book_id, chapter)?.len()))
            .expect("查询有效关系")
    };
    assert_eq!(valid(0), 0, "建立前不应有效");
    assert_eq!(valid(1), 1, "建立章应有效");
    assert_eq!(valid(11), 1, "关闭章（含）仍应有效");
    assert_eq!(valid(12), 0, "关闭后不应有效");
}

#[test]
fn materialize_entity_relation_change_event_and_entry() {
    let (ctx, book_id, _, chen_id) = fixture();
    let now = "2026-01-01T00:00:00Z";
    let run = |payload| {
        ctx.store()
            .with_conn(|conn| materialize(conn, &book_id, &payload, "extract", now))
    };

    // 实体提案 → 物化为 ai_extract 来源。
    run(CodexProposalPayload::Entity {
        category: "faction".to_string(),
        name: "听风楼".to_string(),
        aliases: vec![],
        summary: "江南情报组织".to_string(),
        bio: String::new(),
        chapter: 0,
    })
    .expect("物化实体");
    let tower = ctx
        .codex_entities(&book_id)
        .expect("实体列表")
        .into_iter()
        .find(|entity| entity.name == "听风楼")
        .expect("听风楼");
    assert_eq!(tower.source, "ai_extract");

    // 关系变更提案 → 旧有效关系自动关闭、新关系生效。
    run(CodexProposalPayload::Relation {
        from_name: "沈砚".to_string(),
        to_name: "陈默".to_string(),
        relation: "敌对".to_string(),
        kind: "hostile".to_string(),
        note: String::new(),
        from_chapter: 12,
        is_secret: false,
        evidence: String::new(),
    })
    .expect("物化关系变更");
    let relations = ctx.codex_relations(&book_id).expect("关系列表");
    assert_eq!(relations.len(), 2, "旧关系保留为历史，新关系生效");
    let old = relations.iter().find(|r| r.relation == "师徒").expect("旧关系");
    assert_eq!(old.to_chapter, Some(11), "旧关系应关闭在第 11 章");
    let new_relation = relations.iter().find(|r| r.relation == "敌对").expect("新关系");
    assert_eq!(new_relation.from_chapter, 12);
    assert_eq!(new_relation.to_chapter, None);

    // 事件提案 death → 实体状态联动 dead。
    run(CodexProposalPayload::Event {
        entity_name: "陈默".to_string(),
        kind: "death".to_string(),
        title: "陨落".to_string(),
        detail: String::new(),
        chapter_index: Some(12),
        story_time: String::new(),
    })
    .expect("物化事件");
    let chen = ctx
        .codex_entities(&book_id)
        .expect("实体列表")
        .into_iter()
        .find(|entity| entity.id == chen_id)
        .expect("陈默");
    assert_eq!(chen.status, "dead");

    // 引用不存在实体的条目提案 → 校验错误。
    let err = run(CodexProposalPayload::Entry {
        entity_name: "不存在".to_string(),
        kind: "profile".to_string(),
        title: "外貌".to_string(),
        content: String::new(),
        from_chapter: 0,
    })
    .unwrap_err();
    assert!(matches!(err, AppError::Validation(_)));
}

#[test]
fn decide_proposal_confirms_and_discards() {
    let (ctx, book_id, _, _) = fixture();
    let payload = serde_json::to_string(&CodexProposalPayload::Entity {
        category: "item".to_string(),
        name: "青铜钥匙".to_string(),
        aliases: vec![],
        summary: "贯穿全书的信物".to_string(),
        bio: String::new(),
        chapter: 0,
    })
    .expect("序列化");
    ctx.store()
        .with_conn(|conn| {
            codex::insert_proposal(
                conn,
                &codex::ProposalRecord {
                    id: "p1".to_string(),
                    book_id: book_id.clone(),
                    payload,
                    evidence: "他把钥匙按进掌心。".to_string(),
                    duplicate_of: None,
                    status: "pending".to_string(),
                    source: "extract".to_string(),
                    dedup_key: None,
                    created_at: "now".to_string(),
                    updated_at: "now".to_string(),
                },
            )
        })
        .expect("插入提案");

    ctx.decide_codex_proposal(
        &book_id,
        "p1",
        CodexProposalDecision {
            confirmed: true,
            patch: None,
        },
    )
    .expect("确认提案");
    let items = ctx.codex_entities(&book_id).expect("实体列表");
    assert!(items.iter().any(|entity| entity.name == "青铜钥匙"));

    // 重复处理同一提案应报错。
    let err = ctx
        .decide_codex_proposal(
            &book_id,
            "p1",
            CodexProposalDecision {
                confirmed: false,
                patch: None,
            },
        )
        .unwrap_err();
    assert!(matches!(err, AppError::Validation(_)));
}

/// 检验前置：中文枚举别名入库即归一，未知枚举入库即拒绝；
/// 确认（物化）时不应再有任何枚举障碍。
#[test]
fn proposal_ingestion_validates_and_normalizes() {
    let (ctx, book_id, _, _) = fixture();

    // 中文类别「人物」入库即归一为 character，确认直接成功。
    let outcome = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::Entity {
            category: "人物".to_string(),
            name: "陆迟".to_string(),
            aliases: vec![],
            summary: "男主".to_string(),
            bio: String::new(),
            chapter: 0,
        },
        "他出场了",
    )
    .expect("中文类别提案应入库");
    let InsertOutcome::Inserted(record) = outcome else {
        panic!("首次入库应返回 Inserted");
    };
    ctx.decide_codex_proposal(
        &book_id,
        &record.id,
        CodexProposalDecision {
            confirmed: true,
            patch: None,
        },
    )
    .expect("确认提案");
    let lu = ctx
        .codex_entities(&book_id)
        .expect("实体列表")
        .into_iter()
        .find(|entity| entity.name == "陆迟")
        .expect("陆迟");
    assert_eq!(lu.category, "character", "中文类别应归一为规范值");

    // 未知类别在入库前就拒绝，队列里不出现不合格数据。
    let err = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::Entity {
            category: "门派".to_string(),
            name: "听风楼".to_string(),
            aliases: vec![],
            summary: "情报组织".to_string(),
            bio: String::new(),
            chapter: 0,
        },
        "门派设定",
    )
    .unwrap_err();
    assert!(matches!(err, AppError::Validation(_)));
    assert!(
        ctx.codex_proposals(&book_id)
            .expect("提案列表")
            .is_empty(),
        "被拒绝的提案不应进入待确认队列"
    );
}

#[test]
fn proposal_ingestion_dedupes_pending_duplicates() {
    let (ctx, book_id, _, _) = fixture();
    let entity = |name: &str, category: &str, summary: &str| CodexProposalPayload::Entity {
        category: category.to_string(),
        name: name.to_string(),
        aliases: vec![],
        summary: summary.to_string(),
        bio: String::new(),
        chapter: 0,
    };

    // 实体：首次入库，同名（含中文类别变体、空白差异）第二次命中去重回执。
    let outcome = submit(&ctx, &book_id, entity("重生者", "character", "外来者"), "出场了")
        .expect("首次入库");
    assert!(matches!(outcome, InsertOutcome::Inserted(_)));
    let second = submit(
        &ctx,
        &book_id,
        entity(" 重生者 ", "人物", "另一种描述"),
        "又出场了",
    )
    .expect("重复提交应返回回执而非报错");
    assert!(matches!(second, InsertOutcome::Duplicate(_)), "应判重");
    assert_eq!(
        ctx.codex_proposals(&book_id).expect("提案列表").len(),
        1,
        "重复实体提案不应入队"
    );

    // 条目：同一实体名 + 标题判重，不同标题不拦。
    let entry = |title: &str, content: &str| CodexProposalPayload::Entry {
        entity_name: "重生者".to_string(),
        kind: "profile".to_string(),
        title: title.to_string(),
        content: content.to_string(),
        from_chapter: 0,
    };
    let outcome = submit(&ctx, &book_id, entry("出身", "来自平行空间"), "依据").expect("条目首次入库");
    assert!(matches!(outcome, InsertOutcome::Inserted(_)));
    let entry_dup = submit(&ctx, &book_id, entry(" 出身 ", "换个说法"), "依据")
        .expect("条目重复返回回执");
    assert!(matches!(entry_dup, InsertOutcome::Duplicate(_)));
    let outcome = submit(&ctx, &book_id, entry("能力", "时间回溯"), "依据")
        .expect("不同标题的条目应正常入库");
    assert!(matches!(outcome, InsertOutcome::Inserted(_)));

    // 关系：无序端点对 + 关系描述判重，交换 from/to 也算同一条。
    let relation = |from: &str, to: &str| CodexProposalPayload::Relation {
        from_name: from.to_string(),
        to_name: to.to_string(),
        relation: "对手".to_string(),
        kind: "hostile".to_string(),
        note: String::new(),
        from_chapter: 0,
        is_secret: false,
        evidence: String::new(),
    };
    let outcome = submit(&ctx, &book_id, relation("重生者", "沈砚"), "依据").expect("关系首次入库");
    assert!(matches!(outcome, InsertOutcome::Inserted(_)));
    let relation_dup = submit(&ctx, &book_id, relation("沈砚", "重生者"), "依据")
        .expect("关系重复返回回执");
    assert!(matches!(relation_dup, InsertOutcome::Duplicate(_)));

    // 队列最终只有 4 条：实体 1 + 条目 2 + 关系 1。
    assert_eq!(
        ctx.codex_proposals(&book_id).expect("提案列表").len(),
        4,
        "重复提案全部被闸掉"
    );
}

#[test]
fn entry_validity_window_filters_by_chapter() {
    let (ctx, book_id, _, chen_id) = fixture();
    ctx.save_codex_entry(
        &book_id,
        CodexEntryInput {
            id: None,
            entity_id: Some(chen_id),
            kind: "profile".to_string(),
            title: "身份".to_string(),
            content: Some("在校大学生。".to_string()),
            is_pinned: false,
            from_chapter: Some(1),
            to_chapter: Some(11),
        },
    )
    .expect("建区间条目");

    let valid = |chapter| {
        ctx.store()
            .with_conn(|conn| Ok(codex::list_valid_entries(conn, &book_id, chapter)?.len()))
            .expect("查询有效条目")
    };
    assert_eq!(valid(0), 0, "生效前不应有效");
    assert_eq!(valid(1), 1, "生效章（含）应有效");
    assert_eq!(valid(11), 1, "过期章（含）仍应有效");
    assert_eq!(valid(12), 0, "过期后不应有效");
}

#[test]
fn entry_proposal_with_from_chapter_closes_old_row() {
    let (ctx, book_id, _, chen_id) = fixture();
    ctx.save_codex_entry(
        &book_id,
        CodexEntryInput {
            id: None,
            entity_id: Some(chen_id),
            kind: "profile".to_string(),
            title: "身份".to_string(),
            content: Some("在校大学生。".to_string()),
            is_pinned: false,
            from_chapter: None,
            to_chapter: None,
        },
    )
    .expect("建旧条目");

    // 带 fromChapter 的新条目提案 → 物化时自动把同名旧行关到前一章。
    ctx.store()
        .with_conn(|conn| {
            materialize(
                conn,
                &book_id,
                &CodexProposalPayload::Entry {
                    entity_name: "陈默".to_string(),
                    kind: "profile".to_string(),
                    title: "身份".to_string(),
                    content: "出版社编辑。".to_string(),
                    from_chapter: 12,
                },
                "chat",
                "2026-01-01T00:00:00Z",
            )
        })
        .expect("物化条目变更");

    let entries = ctx.codex_entries(&book_id).expect("条目列表");
    assert_eq!(entries.len(), 2, "旧行保留为历史，新行生效");
    let old = entries.iter().find(|e| e.content.contains("大学生")).expect("旧行");
    assert_eq!(old.to_chapter, Some(11), "旧行应关闭在第 11 章");
    let new_entry = entries.iter().find(|e| e.content.contains("编辑")).expect("新行");
    assert_eq!(new_entry.from_chapter, 12);
    assert_eq!(new_entry.to_chapter, None);
}

#[test]
fn entry_close_proposal_expires_existing_entry() {
    let (ctx, book_id, _, chen_id) = fixture();
    ctx.save_codex_entry(
        &book_id,
        CodexEntryInput {
            id: None,
            entity_id: Some(chen_id),
            kind: "profile".to_string(),
            title: "身份".to_string(),
            content: Some("在校大学生。".to_string()),
            is_pinned: false,
            from_chapter: None,
            to_chapter: None,
        },
    )
    .expect("建条目");

    // entry_close 提案 → 物化关到 toChapter（含）。
    ctx.store()
        .with_conn(|conn| {
            materialize(
                conn,
                &book_id,
                &CodexProposalPayload::EntryClose {
                    entity_name: "陈默".to_string(),
                    title: "身份".to_string(),
                    to_chapter: 11,
                },
                "chat",
                "2026-01-01T00:00:00Z",
            )
        })
        .expect("物化条目过期");
    let entries = ctx.codex_entries(&book_id).expect("条目列表");
    assert_eq!(entries[0].to_chapter, Some(11), "条目应过期在第 11 章");

    // 已无未过期同名条目 → 明确报错，给模型可重试的回执。
    let err = ctx
        .store()
        .with_conn(|conn| {
            materialize(
                conn,
                &book_id,
                &CodexProposalPayload::EntryClose {
                    entity_name: "陈默".to_string(),
                    title: "身份".to_string(),
                    to_chapter: 12,
                },
                "chat",
                "2026-01-01T00:00:00Z",
            )
        })
        .unwrap_err();
    assert!(matches!(err, AppError::Validation(_)));
}

#[test]
fn entry_interval_and_close_proposals_ingest_and_materialize() {
    let (ctx, book_id, _, _) = fixture();

    // 条目提案带 fromChapter。
    let first = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::Entry {
            entity_name: "沈砚".to_string(),
            kind: "profile".to_string(),
            title: "身份".to_string(),
            content: "在校大学生".to_string(),
            from_chapter: 1,
        },
        "他上大学了",
    )
    .expect("条目提案入库");

    // 条目过期提案。
    let second = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::EntryClose {
            entity_name: "沈砚".to_string(),
            title: "身份".to_string(),
            to_chapter: 11,
        },
        "他毕业了",
    )
    .expect("过期提案入库");

    // 换内容的条目提案，fromChapter 再推进。
    let third = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::Entry {
            entity_name: "沈砚".to_string(),
            kind: "profile".to_string(),
            title: "身份".to_string(),
            content: "出版社编辑".to_string(),
            from_chapter: 12,
        },
        "换了新工作",
    )
    .expect("第二条条目提案入库");

    let ids = [first, second, third];
    for outcome in ids {
        let InsertOutcome::Inserted(record) = outcome else {
            panic!("三条提案都应入队");
        };
        ctx.decide_codex_proposal(
            &book_id,
            &record.id,
            CodexProposalDecision {
                confirmed: true,
                patch: None,
            },
        )
        .expect("确认提案");
    }
    let entries = ctx.codex_entries(&book_id).expect("条目列表");
    let expired = entries.iter().find(|e| e.content.contains("大学生")).expect("旧行");
    assert_eq!(expired.to_chapter, Some(11));
    let current = entries.iter().find(|e| e.content.contains("编辑")).expect("新行");
    assert_eq!(current.from_chapter, 12);
}

#[test]
fn edit_and_delete_proposals_materialize() {
    let (ctx, book_id, _, chen_id) = fixture();
    ctx.save_codex_entry(
        &book_id,
        CodexEntryInput {
            id: None,
            entity_id: Some(chen_id.clone()),
            kind: "profile".to_string(),
            title: "身份".to_string(),
            content: Some("在校大学生。".to_string()),
            is_pinned: false,
            from_chapter: None,
            to_chapter: None,
        },
    )
    .expect("建条目");
    ctx.save_codex_event(
        &book_id,
        CodexEventInput {
            id: None,
            entity_id: chen_id.clone(),
            kind: "custom".to_string(),
            title: "雪夜来访".to_string(),
            detail: Some("陈默夜访沈宅。".to_string()),
            chapter_index: None,
            story_time: None,
            importance: None,
        },
    )
    .expect("建事件");
    let now = "2026-01-01T00:00:00Z";
    let run = |payload| {
        ctx.store()
            .with_conn(|conn| materialize(conn, &book_id, &payload, "chat", now))
    };

    // 改实体：改名 + 改简介。
    run(CodexProposalPayload::EntityEdit {
        name: "陈默".to_string(),
        new_name: Some("陈墨".to_string()),
        category: None,
        aliases: None,
        summary: Some("改过简介的旧友".to_string()),
    })
    .expect("物化实体编辑");
    let chen = ctx
        .codex_entities(&book_id)
        .expect("实体列表")
        .into_iter()
        .find(|entity| entity.name == "陈墨")
        .expect("改名后的实体");
    assert!(chen.summary.contains("改过简介"));

    // 改条目：改内容。
    run(CodexProposalPayload::EntryEdit {
        entity_name: "陈墨".to_string(),
        title: "身份".to_string(),
        new_title: None,
        kind: None,
        content: Some("出版社编辑。".to_string()),
    })
    .expect("物化条目编辑");
    let entries = ctx.codex_entries(&book_id).expect("条目列表");
    assert_eq!(entries.len(), 1, "编辑应原地更新，不新增行");
    assert!(entries[0].content.contains("编辑"));

    // 改关系：师徒 → 敌对（原地改，不开新行）。
    run(CodexProposalPayload::RelationEdit {
        from_name: "沈砚".to_string(),
        to_name: "陈墨".to_string(),
        relation: "师徒".to_string(),
        new_relation: Some("敌对".to_string()),
        kind: Some("hostile".to_string()),
        note: None,
    })
    .expect("物化关系编辑");
    let relations = ctx.codex_relations(&book_id).expect("关系列表");
    assert_eq!(relations.len(), 1, "编辑应原地更新，不开新行");
    assert_eq!(relations[0].relation, "敌对");
    assert_eq!(relations[0].kind, "hostile");

    // 改事件：改经过 + 补章号。
    run(CodexProposalPayload::EventEdit {
        entity_name: "陈墨".to_string(),
        title: "雪夜来访".to_string(),
        new_title: None,
        kind: None,
        detail: Some("雨夜来访。".to_string()),
        chapter_index: Some(Some(2)),
        story_time: None,
    })
    .expect("物化事件编辑");
    let event = ctx
        .codex_events(&book_id)
        .expect("事件列表")
        .into_iter()
        .find(|event| event.title == "雪夜来访")
        .expect("事件");
    assert!(event.detail.contains("雨夜"));
    assert_eq!(event.chapter_index, Some(2));

    // 定位失败给明确报错：编辑不存在的事件。
    let err = run(CodexProposalPayload::EventEdit {
        entity_name: "陈墨".to_string(),
        title: "不存在".to_string(),
        new_title: None,
        kind: None,
        detail: None,
        chapter_index: None,
        story_time: None,
    })
    .unwrap_err();
    assert!(matches!(err, AppError::Validation(_)));

    // 删事件 / 删条目 / 删关系。
    run(CodexProposalPayload::EventDelete {
        entity_name: "陈墨".to_string(),
        title: "雪夜来访".to_string(),
    })
    .expect("物化事件删除");
    assert!(ctx.codex_events(&book_id).expect("事件列表").is_empty());

    run(CodexProposalPayload::EntryDelete {
        entity_name: "陈墨".to_string(),
        title: "身份".to_string(),
    })
    .expect("物化条目删除");
    assert!(ctx.codex_entries(&book_id).expect("条目列表").is_empty());

    run(CodexProposalPayload::RelationDelete {
        from_name: "沈砚".to_string(),
        to_name: "陈墨".to_string(),
        relation: "敌对".to_string(),
    })
    .expect("物化关系删除");
    assert!(ctx.codex_relations(&book_id).expect("关系列表").is_empty());

    // 删实体：级联清掉该实体的条目/关系/事件。
    run(CodexProposalPayload::EntityDelete {
        name: "陈墨".to_string(),
    })
    .expect("物化实体删除");
    let entities = ctx.codex_entities(&book_id).expect("实体列表");
    assert_eq!(entities.len(), 1);
    assert_eq!(entities[0].name, "沈砚");
}

#[test]
fn edit_delete_proposals_ingest_dedupe_and_materialize() {
    let (ctx, book_id, _, chen_id) = fixture();
    ctx.save_codex_entry(
        &book_id,
        CodexEntryInput {
            id: None,
            entity_id: Some(chen_id),
            kind: "profile".to_string(),
            title: "身份".to_string(),
            content: Some("在校大学生。".to_string()),
            is_pinned: false,
            from_chapter: None,
            to_chapter: None,
        },
    )
    .expect("建条目");

    // 编辑提案与删除提案入库。
    let edit = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::EntryEdit {
            entity_name: "陈默".to_string(),
            title: "身份".to_string(),
            new_title: None,
            kind: None,
            content: Some("出版社编辑".to_string()),
        },
        "他毕业了",
    )
    .expect("编辑提案入库");
    let delete = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::EntityDelete {
            name: "沈砚".to_string(),
        },
        "测试冗余实体",
    )
    .expect("删除提案入库");

    // 相同的删除提案再次提交 → 去重回执，不重复入队。
    let duplicate = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::EntityDelete {
            name: "沈砚".to_string(),
        },
        "又一次",
    )
    .expect("重复删除提案");
    assert!(matches!(duplicate, InsertOutcome::Duplicate(_)));

    assert!(matches!(edit, InsertOutcome::Inserted(_)));
    assert!(matches!(delete, InsertOutcome::Inserted(_)));
    let proposals = ctx.codex_proposals(&book_id).expect("提案列表");
    assert_eq!(proposals.len(), 2, "重复提案应被去重");

    // 逐条确认，物化不应报错。
    for proposal in proposals {
        ctx.decide_codex_proposal(
            &book_id,
            &proposal.id,
            CodexProposalDecision {
                confirmed: true,
                patch: None,
            },
        )
        .expect("确认提案");
    }
    let entries = ctx.codex_entries(&book_id).expect("条目列表");
    assert!(entries[0].content.contains("编辑"), "条目内容应已更新");
    assert_eq!(ctx.codex_entities(&book_id).expect("实体列表").len(), 1);
}

#[test]
fn extract_output_parser_is_lenient() {
    let text = r#"好的，以下是提取结果：
[
  {"type":"entity","category":"character","name":"苏青","aliases":[],"summary":"药铺掌柜","evidence":"苏青拨算盘"},
  {"type":"event","entity_name":"苏青","kind":"leave","title":"离城","chapter_index":3,"evidence":"苏青连夜出城"},
  {"type":"bad","x":1},
  "不是对象"
]"#;
    let parsed = parse_extract_output(text, 10);
    assert_eq!(parsed.len(), 2, "坏条目应跳过");
    assert!(matches!(parsed[0].0, CodexProposalPayload::Entity { .. }));
    assert_eq!(parsed[0].1, "苏青拨算盘");

    assert!(parse_extract_output("没有数组", 10).is_empty());
    assert!(parse_extract_output("[]", 10).is_empty());

    let items = (0..5)
        .map(|index| {
            format!(
                r#"{{"type":"event","entity_name":"A","kind":"custom","title":"t{index}","chapter_index":1}}"#
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(parse_extract_output(&format!("[{items}]"), 2).len(), 2, "应受上限约束");
}

#[test]
fn entity_proposal_marks_duplicate_of_existing() {
    let (ctx, book_id, _, _) = fixture();

    // 别名去重：陈默已存在，重名提案入队并标记 duplicate_of 指向它。
    let outcome = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::Entity {
            category: "character".to_string(),
            name: "老陈".to_string(),
            aliases: vec![],
            summary: "重名提案".to_string(),
            bio: String::new(),
            chapter: 0,
        },
        "依据",
    )
    .expect("提案");
    let InsertOutcome::Inserted(record) = outcome else {
        panic!("首次入库应返回 Inserted");
    };
    let proposals = ctx.codex_proposals(&book_id).expect("提案列表");
    assert_eq!(proposals.len(), 1);
    let chen = ctx
        .codex_entities(&book_id)
        .expect("实体列表")
        .into_iter()
        .find(|entity| entity.name == "陈默")
        .expect("陈默");
    assert_eq!(
        proposals[0].duplicate_of.as_deref(),
        Some(chen.id.as_str()),
        "重名提案应标记 duplicate_of"
    );
    assert_eq!(proposals[0].id, record.id);
}

#[test]
fn invalid_proposal_rejected_at_ingestion_time() {
    let (ctx, book_id, _, _) = fixture();

    // 检验前置：超长简介在入库时即被拒绝，报错返回给调用方，而非确认物化时才炸。
    let summary = "一".repeat(101);
    let error = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::Entity {
            category: "character".to_string(),
            name: "沈易真".to_string(),
            aliases: vec![],
            summary,
            bio: String::new(),
            chapter: 0,
        },
        "依据",
    )
    .expect_err("超长简介应入库失败");
    assert!(error.to_string().contains("实体简介不能超过 100 字"));

    // 合格提案正常入队。
    let outcome = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::Entity {
            category: "character".to_string(),
            name: "沈易真".to_string(),
            aliases: vec![],
            summary: "败家子".to_string(),
            bio: String::new(),
            chapter: 0,
        },
        "依据",
    )
    .expect("合格提案");
    assert!(matches!(outcome, InsertOutcome::Inserted(_)));
}

#[test]
fn missing_targets_rejected_at_ingestion_time() {
    let (ctx, book_id, _, chen_id) = fixture();
    ctx.save_codex_event(
        &book_id,
        CodexEventInput {
            id: None,
            entity_id: chen_id,
            kind: "custom".to_string(),
            title: "雪夜来访".to_string(),
            detail: None,
            chapter_index: None,
            story_time: None,
            importance: None,
        },
    )
    .expect("建事件");

    // 删不存在的事件（幻觉标题）：入库即拒绝，不进待确认队列。
    let error = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::EventDelete {
            entity_name: "陈默".to_string(),
            title: "例汤".to_string(),
        },
        "",
    )
    .expect_err("不存在的事件应入库失败");
    assert!(error.to_string().contains("没有「例汤」事件"));

    // 删不存在的实体：同样拒绝。
    let error = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::EntityDelete {
            name: "不存在的人".to_string(),
        },
        "",
    )
    .expect_err("不存在的实体应入库失败");
    assert!(error.to_string().contains("实体「不存在的人」不存在"));

    // 删不存在的有效关系：拒绝。
    let error = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::RelationDelete {
            from_name: "沈砚".to_string(),
            to_name: "陈默".to_string(),
            relation: "敌对".to_string(),
        },
        "",
    )
    .expect_err("不存在的关系应入库失败");
    assert!(error.to_string().contains("没有「敌对」的有效关系"));

    // 合法的删除提案不受影响，正常入队且能确认物化。
    let outcome = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::EventDelete {
            entity_name: "陈默".to_string(),
            title: "雪夜来访".to_string(),
        },
        "",
    )
    .expect("合法删除提案");
    assert!(matches!(outcome, InsertOutcome::Inserted(_)));
    let proposals = ctx.codex_proposals(&book_id).expect("提案列表");
    assert_eq!(proposals.len(), 1, "被拒绝的提案不应入队");
    ctx.decide_codex_proposal(
        &book_id,
        &proposals[0].id,
        CodexProposalDecision {
            confirmed: true,
            patch: None,
        },
    )
    .expect("确认提案");
    assert!(ctx.codex_events(&book_id).expect("事件列表").is_empty());
}

// ---------- 提案卡管理（Agent 纠正 / 撤回） ----------

/// 一条沈砚的事实提案捷径。
fn fact_payload(text: &str) -> CodexProposalPayload {
    CodexProposalPayload::Fact {
        entity_name: "沈砚".to_string(),
        text: text.to_string(),
        facet: "habit".to_string(),
        slot: None,
        from_chapter: 1,
        evidence: String::new(),
    }
}

#[test]
fn update_proposal_rewrites_pending_payload_in_place() {
    let (ctx, book_id, _, _) = fixture();
    let record = match submit(&ctx, &book_id, fact_payload("惯用右手"), "").expect("入库") {
        InsertOutcome::Inserted(record) => record,
        _ => panic!("应当正常入队"),
    };
    let outcome = ctx
        .store()
        .with_conn(|conn| {
            update_proposal_record(conn, &book_id, &record.id, &fact_payload("惯用左手"), "第 1 章正文")
        })
        .expect("更新");
    let UpdateOutcome::Updated(updated) = outcome else {
        panic!("应当原地更新");
    };
    assert_eq!(updated.id, record.id, "id 不变");
    assert_eq!(updated.status, "pending");
    assert!(updated.payload.contains("惯用左手"), "载荷已替换");
    assert_eq!(updated.evidence, "第 1 章正文");
    // 待确认清单里只有这一条，摘要是新内容。
    let summaries = ctx
        .store()
        .with_conn(|conn| list_pending_summaries(conn, &book_id))
        .expect("清单");
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].label, "新事实");
    assert!(summaries[0].summary.contains("惯用左手"));
}

#[test]
fn update_proposal_rejects_decided_proposal() {
    let (ctx, book_id, _, _) = fixture();
    let record = match submit(&ctx, &book_id, fact_payload("惯用右手"), "").expect("入库") {
        InsertOutcome::Inserted(record) => record,
        _ => panic!("应当正常入队"),
    };
    ctx.store()
        .with_conn(|conn| discard_proposal_record(conn, &book_id, &record.id))
        .expect("撤回");
    // 已撤回的提案不能再修改，也不能重复撤回。
    let error = ctx
        .store()
        .with_conn(|conn| {
            update_proposal_record(conn, &book_id, &record.id, &fact_payload("惯用左手"), "")
        })
        .expect_err("已撤回的提案应拒绝修改");
    assert!(error.to_string().contains("不能再修改"));
    let error = ctx
        .store()
        .with_conn(|conn| discard_proposal_record(conn, &book_id, &record.id))
        .expect_err("重复撤回应失败");
    assert!(error.to_string().contains("已处理过"));
    // 不属于本书的提案按不存在处理。
    let error = ctx
        .store()
        .with_conn(|conn| discard_proposal_record(conn, "别的书", &record.id))
        .expect_err("跨书撤回应失败");
    assert!(error.to_string().contains("不属于这本书"));
}

#[test]
fn update_proposal_duplicate_keeps_original_payload() {
    let (ctx, book_id, _, _) = fixture();
    let first = match submit(&ctx, &book_id, fact_payload("惯用右手"), "").expect("入库") {
        InsertOutcome::Inserted(record) => record,
        _ => panic!("应当正常入队"),
    };
    let second = match submit(&ctx, &book_id, fact_payload("怕黑"), "").expect("入库") {
        InsertOutcome::Inserted(record) => record,
        _ => panic!("应当正常入队"),
    };
    // 把第二张卡改成与第一张相同的内容：撞键拒绝，原载荷不动。
    let outcome = ctx
        .store()
        .with_conn(|conn| {
            update_proposal_record(conn, &book_id, &second.id, &fact_payload("惯用右手"), "")
        })
        .expect("更新返回回执而非报错");
    let UpdateOutcome::Duplicate(existing) = outcome else {
        panic!("应当撞键");
    };
    assert_eq!(existing, first.id);
    let proposals = ctx.codex_proposals(&book_id).expect("提案列表");
    let second_card = proposals.iter().find(|p| p.id == second.id).expect("第二张卡");
    assert!(
        serde_json::to_string(&second_card.payload).unwrap().contains("怕黑"),
        "原载荷未被覆盖"
    );
}

#[test]
fn discard_frees_dedup_key_for_resubmission() {
    let (ctx, book_id, _, _) = fixture();
    let record = match submit(&ctx, &book_id, fact_payload("惯用右手"), "").expect("入库") {
        InsertOutcome::Inserted(record) => record,
        _ => panic!("应当正常入队"),
    };
    ctx.store()
        .with_conn(|conn| discard_proposal_record(conn, &book_id, &record.id))
        .expect("撤回");
    // 撤回后同一内容重新提交应正常入队（被丢弃的历史不参与比对）。
    let outcome = submit(&ctx, &book_id, fact_payload("惯用右手"), "").expect("重新入库");
    assert!(matches!(outcome, InsertOutcome::Inserted(_)));
    // 清单只剩重新提交的这一条。
    let summaries = ctx
        .store()
        .with_conn(|conn| list_pending_summaries(conn, &book_id))
        .expect("清单");
    assert_eq!(summaries.len(), 1);
}

#[test]
fn dangling_references_rejected_at_ingestion_time() {
    let (ctx, book_id, _, _) = fixture();
    ctx.create_chapter(&book_id, Some("第一章".to_string()))
        .expect("建第 1 章");

    // 剧情线推进：标题是模型自己概括的，库里没有这条剧情线 → 入库即拒绝。
    let beat = |title: &str, chapter: i64| CodexProposalPayload::ThreadBeat {
        title: title.to_string(),
        chapter,
        note: "苏禾收钱默许".to_string(),
        evidence: String::new(),
    };
    let error = submit(&ctx, &book_id, beat("周牧抱大腿求生", 1), "")
        .expect_err("不存在的剧情线应入库失败");
    assert!(error.to_string().contains("剧情线「周牧抱大腿求生」不存在"));
    assert!(error.to_string().contains("list_threads"));

    // 先提交新剧情线提案后，同一轮的推进提案可以入队（确认时需先确认剧情线）。
    submit(
        &ctx,
        &book_id,
        CodexProposalPayload::Thread {
            kind: "conflict".to_string(),
            title: "周牧抱大腿求生".to_string(),
            summary: "周牧靠讨好陈默求生".to_string(),
            parties: vec!["陈默".to_string()],
            planted_chapter: 1,
            evidence: String::new(),
        },
        "",
    )
    .expect("新剧情线提案");
    assert!(matches!(
        submit(&ctx, &book_id, beat("周牧抱大腿求生", 1), "").expect("推进提案应入库"),
        InsertOutcome::Inserted(_)
    ));

    // 章节不存在的推进 / 摘要：拒绝。
    let error = submit(&ctx, &book_id, beat("周牧抱大腿求生", 9), "")
        .expect_err("不存在的章节应入库失败");
    assert!(error.to_string().contains("第 9 章不存在"));
    let error = submit(
        &ctx,
        &book_id,
        CodexProposalPayload::Summary {
            chapter: 9,
            summary: "苏禾在医院补缴押金。".to_string(),
            ending_mood: "压抑".to_string(),
            threads_touched: vec![],
            evidence: String::new(),
        },
        "",
    )
    .expect_err("不存在的章节应入库失败");
    assert!(error.to_string().contains("第 9 章不存在"));

    // 引用不存在实体的事实：拒绝；别名命中已有实体则正常入队。
    let fact = |name: &str| CodexProposalPayload::Fact {
        entity_name: name.to_string(),
        text: "惯用左手".to_string(),
        facet: "habit".to_string(),
        slot: None,
        from_chapter: 1,
        evidence: String::new(),
    };
    let error = submit(&ctx, &book_id, fact("苏禾"), "").expect_err("不存在的实体应入库失败");
    assert!(error.to_string().contains("实体「苏禾」不存在"));
    assert!(matches!(
        submit(&ctx, &book_id, fact("老陈"), "").expect("别名命中应入库"),
        InsertOutcome::Inserted(_)
    ));

    // 队列里只有剧情线 + 推进 + 事实三条，被拒绝的都没混进去。
    assert_eq!(ctx.codex_proposals(&book_id).expect("提案列表").len(), 3);
}
