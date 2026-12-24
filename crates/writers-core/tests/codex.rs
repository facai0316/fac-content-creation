//! codex 行为测试：迁移、CRUD、注入装配、提案物化、提取解析与 Agent 工具。

use writers_core::commands::codex::{codex_agent_tools, materialize, parse_extract_output};
use writers_core::commands::AppContext;
use writers_core::shared::dto::{
    BookInput, CodexEntityInput, CodexEntryInput, CodexEventInput, CodexProposalDecision,
    CodexProposalPayload, CodexRelationInput,
};
use writers_core::shared::error::AppError;
use writers_core::store::{codex, Store};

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
fn injection_block_has_pinned_recall_relations_and_events() {
    let (ctx, book_id, shen_id, chen_id) = fixture();

    // 全书级常驻规则 + 陈默的实体级常驻条目。
    ctx.save_codex_entry(
        &book_id,
        CodexEntryInput {
            id: None,
            entity_id: None,
            kind: "style".to_string(),
            title: "叙事规则".to_string(),
            content: Some("全文第三人称限制视角，禁止全知。".to_string()),
            is_pinned: true,
            from_chapter: None,
            to_chapter: None,
        },
    )
    .expect("建规则");
    ctx.save_codex_entry(
        &book_id,
        CodexEntryInput {
            id: None,
            entity_id: Some(chen_id.clone()),
            kind: "profile".to_string(),
            title: "外貌".to_string(),
            content: Some("左眉有一道旧疤。".to_string()),
            is_pinned: true,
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
            kind: "join".to_string(),
            title: "进城".to_string(),
            detail: None,
            chapter_index: Some(2),
            story_time: None,
            importance: None,
        },
    )
    .expect("建事件");

    // tail 提到别名「老陈」→ 召回陈默整包；沈砚是常驻实体也应出现。
    let (bundles, block) = ctx
        .build_codex_block(&book_id, 12, "门外传来脚步声，老陈推门进来。")
        .expect("装配注入块");
    assert_eq!(bundles.len(), 2, "常驻沈砚 + 召回陈默");

    assert!(block.contains("【全书】叙事规则"), "全书级常驻条目应在最前");
    assert!(block.contains("沈砚（角色）"), "常驻实体应注入");
    assert!(block.contains("陈默（角色），别名：老陈"), "召回实体应带别名");
    assert!(block.contains("关系：沈砚=师徒"), "有效关系应注入");
    assert!(block.contains("近事：第2章 进城"), "近事应注入");
    assert!(block.chars().count() <= 1600, "注入块不应超出预算");
    let _ = shen_id;
}

#[test]
fn injection_block_skips_unrelated_entities() {
    let (ctx, book_id, _, _) = fixture();
    let (_, block) = ctx
        .build_codex_block(&book_id, 12, "一段与设定人物无关的风景描写。")
        .expect("装配注入块");
    // 沈砚是常驻实体，仍会出现；陈默未被点名则不出现。
    assert!(block.contains("沈砚"));
    assert!(!block.contains("陈默（角色）"));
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
    use writers_core::agent::AgentTool;

    let (ctx, book_id, _, _) = fixture();
    let tool = codex_agent_tools(ctx.store())
        .into_iter()
        .find(|tool| tool.name() == "propose_codex")
        .expect("propose_codex 工具");

    // 中文类别「人物」入库即归一为 character，确认直接成功。
    let output = tool
        .call(&format!(
            r#"{{"book_id":"{book_id}","evidence":"他出场了","type":"entity","category":"人物","name":"陆迟","summary":"男主"}}"#
        ))
        .expect("中文类别提案应入库");
    for proposal in ctx.codex_proposals(&book_id).expect("提案列表") {
        println!("DEBUG stored payload: {:?}", proposal.payload);
    }
    let proposal_id = serde_json::from_str::<serde_json::Value>(&output)
        .expect("输出 JSON")["proposal_id"]
        .as_str()
        .expect("proposal_id")
        .to_string();
    ctx.decide_codex_proposal(
        &book_id,
        &proposal_id,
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
    let err = tool
        .call(&format!(
            r#"{{"book_id":"{book_id}","evidence":"门派设定","type":"entity","category":"门派","name":"听风楼","summary":"情报组织"}}"#
        ))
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
    use writers_core::agent::AgentTool;

    let (ctx, book_id, _, _) = fixture();
    let tool = codex_agent_tools(ctx.store())
        .into_iter()
        .find(|tool| tool.name() == "propose_codex")
        .expect("propose_codex 工具");

    // 实体：首次入库，同名（含中文类别变体、空白差异）第二次命中去重回执。
    tool.call(&format!(
        r#"{{"book_id":"{book_id}","evidence":"出场了","type":"entity","category":"character","name":"重生者","summary":"外来者"}}"#
    ))
    .expect("首次入库");
    let second = tool
        .call(&format!(
            r#"{{"book_id":"{book_id}","evidence":"又出场了","type":"entity","category":"人物","name":" 重生者 ","summary":"另一种描述"}}"#
        ))
        .expect("重复提交应返回回执而非报错");
    let value = serde_json::from_str::<serde_json::Value>(&second).expect("输出 JSON");
    assert_eq!(value["duplicate"], serde_json::json!(true), "应判重");
    assert_eq!(
        ctx.codex_proposals(&book_id).expect("提案列表").len(),
        1,
        "重复实体提案不应入队"
    );

    // 条目：同一实体名 + 标题判重，不同标题不拦。
    tool.call(&format!(
        r#"{{"book_id":"{book_id}","evidence":"依据","type":"entry","entityName":"重生者","title":"出身","content":"来自平行空间"}}"#
    ))
    .expect("条目首次入库");
    let entry_dup = tool
        .call(&format!(
            r#"{{"book_id":"{book_id}","evidence":"依据","type":"entry","entityName":"重生者","title":" 出身 ","content":"换个说法"}}"#
        ))
        .expect("条目重复返回回执");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&entry_dup).expect("输出 JSON")["duplicate"],
        serde_json::json!(true)
    );
    tool.call(&format!(
        r#"{{"book_id":"{book_id}","evidence":"依据","type":"entry","entityName":"重生者","title":"能力","content":"时间回溯"}}"#
    ))
    .expect("不同标题的条目应正常入库");

    // 关系：无序端点对 + 关系描述判重，交换 from/to 也算同一条。
    tool.call(&format!(
        r#"{{"book_id":"{book_id}","evidence":"依据","type":"relation","fromName":"重生者","toName":"沈砚","relation":"对手","kind":"hostile"}}"#
    ))
    .expect("关系首次入库");
    let relation_dup = tool
        .call(&format!(
            r#"{{"book_id":"{book_id}","evidence":"依据","type":"relation","fromName":"沈砚","toName":"重生者","relation":"对手"}}"#
        ))
        .expect("关系重复返回回执");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&relation_dup).expect("输出 JSON")["duplicate"],
        serde_json::json!(true)
    );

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

    // 注入块在第 12 章不再包含该条目。
    let (_, block) = ctx
        .build_codex_block(&book_id, 12, "老陈推门进来。")
        .expect("装配注入块");
    assert!(!block.contains("在校大学生"), "过期条目不应注入");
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
fn propose_tool_accepts_entry_interval_and_close() {
    let (ctx, book_id, _, _) = fixture();
    let tool = codex_agent_tools(ctx.store())
        .into_iter()
        .find(|tool| tool.name() == "propose_codex")
        .expect("propose_codex 工具");

    // 条目提案带 fromChapter。
    tool.call(&format!(
        r#"{{"book_id":"{book_id}","evidence":"他上大学了","type":"entry","entityName":"沈砚","title":"身份","content":"在校大学生","fromChapter":1}}"#
    ))
    .expect("条目提案入库");

    // 条目过期提案。
    tool.call(&format!(
        r#"{{"book_id":"{book_id}","evidence":"他毕业了","type":"entry_close","entityName":"沈砚","title":"身份","toChapter":11}}"#
    ))
    .expect("过期提案入库");

    // snake_case 字段别名同样接受。
    tool.call(&format!(
        r#"{{"book_id":"{book_id}","evidence":"换了新工作","type":"entry","entity_name":"沈砚","title":"身份","content":"出版社编辑","from_chapter":12}}"#
    ))
    .expect("snake_case 条目提案入库");

    let proposals = ctx.codex_proposals(&book_id).expect("提案列表");
    assert_eq!(proposals.len(), 3, "三条提案都应入队");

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
fn edit_delete_tools_submit_and_dedupe() {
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
    let tools = codex_agent_tools(ctx.store());
    let edit = tools
        .into_iter()
        .find(|tool| tool.name() == "edit_codex")
        .expect("edit_codex 工具");
    let delete = codex_agent_tools(ctx.store())
        .into_iter()
        .find(|tool| tool.name() == "delete_codex")
        .expect("delete_codex 工具");

    // 编辑提案（camelCase）与删除提案。
    edit.call(&format!(
        r#"{{"book_id":"{book_id}","evidence":"他毕业了","type":"entry_edit","entityName":"陈默","title":"身份","content":"出版社编辑"}}"#
    ))
    .expect("编辑提案入库");
    delete
        .call(&format!(
            r#"{{"book_id":"{book_id}","evidence":"测试冗余实体","type":"entity_delete","name":"沈砚"}}"#
        ))
        .expect("删除提案入库");

    // 相同的删除提案再次提交 → 去重回执，不重复入队。
    let output = delete
        .call(&format!(
            r#"{{"book_id":"{book_id}","evidence":"又一次","type":"entity_delete","name":"沈砚"}}"#
        ))
        .expect("重复删除提案");
    assert!(output.contains("duplicate"));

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
fn agent_tools_search_get_propose_and_snapshot() {
    let (ctx, book_id, _, _) = fixture();
    let tools = codex_agent_tools(ctx.store());
    let tool = |name: &str| {
        tools
            .iter()
            .find(|candidate| candidate.name() == name)
            .expect("工具应已注册")
    };

    // search_codex：命中别名。
    let result = tool("search_codex")
        .call(&format!(r#"{{"book_id":"{book_id}","query":"老陈"}}"#))
        .expect("搜索");
    assert!(result.contains("陈默"));

    // get_entity：按别名取整包。
    let result = tool("get_entity")
        .call(&format!(r#"{{"book_id":"{book_id}","name":"老陈"}}"#))
        .expect("取实体");
    assert!(result.contains("\"name\":\"陈默\""));
    assert!(result.contains("师徒"));

    // propose_codex：入队 + 别名去重（陈默已存在，duplicate_of 指向它）。
    let result = tool("propose_codex")
        .call(&format!(
            r#"{{"book_id":"{book_id}","type":"entity","category":"character","name":"老陈","aliases":[],"summary":"重名提案","evidence":"依据"}}"#
        ))
        .expect("提案");
    assert!(result.contains("proposal_id"));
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

    // graph_snapshot：第 12 章快照包含实体与有效关系。
    let result = tool("graph_snapshot")
        .call(&format!(r#"{{"book_id":"{book_id}","chapter":12}}"#))
        .expect("快照");
    assert!(result.contains("沈砚"));
    assert!(result.contains("师徒"));
}
