//! 02 阶段账本 API 测试：每类数据的保存 / 列表 / 删除，外加验收红线
//! （长度校验、别名唯一、样章单启用、知情开关）与提案物化。

use writers_core::commands::codex::materialize;
use writers_core::commands::AppContext;
use writers_core::shared::dto::*;
use writers_core::shared::error::AppError;
use writers_core::store::{codex, Store};

fn ctx_in_memory() -> AppContext {
    AppContext::from_parts(
        Store::open_in_memory().expect("内存库初始化"),
        std::sync::Arc::new(writers_core::llm::secrets::MemorySecretStore::default()),
        std::env::temp_dir(),
    )
}

/// 建书（自带第 1 章）+ 两章 + 一个实体，返回 (ctx, book_id, ch1_id, ch2_id, entity_id)。
fn fixture() -> (AppContext, String, String, String, String) {
    let ctx = ctx_in_memory();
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
        .expect("第 1 章");
    let ch2 = ctx.create_chapter(&book.id, Some("第二章".to_string())).expect("建第 2 章");
    let entity = ctx
        .save_codex_entity(
            &book.id,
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
        .expect("建实体");
    (ctx, book.id, ch1.id, ch2.id, entity.id)
}

fn materialize_ok(ctx: &AppContext, book_id: &str, payload: &CodexProposalPayload) {
    ctx.store()
        .with_conn(|conn| materialize(conn, book_id, payload, "manual", "2026-01-01T00:00:00Z"))
        .expect("物化");
}

#[test]
fn alias_save_list_delete_and_uniqueness() {
    let (ctx, book_id, _, _, entity_id) = fixture();
    let alias = ctx
        .save_codex_alias(
            &book_id,
            CodexAliasInput {
                id: None,
                entity_id: entity_id.clone(),
                alias: "沈先生".to_string(),
            },
        )
        .expect("保存别名");
    let list = ctx.codex_aliases(&book_id).expect("列别名");
    assert!(list.iter().any(|item| item.id == alias.id && item.alias == "沈先生"));

    // 同一本书重复别名返回校验错误。
    let err = ctx
        .save_codex_alias(
            &book_id,
            CodexAliasInput {
                id: None,
                entity_id: entity_id.clone(),
                alias: "沈先生".to_string(),
            },
        )
        .expect_err("重复别名应被拒绝");
    assert!(matches!(err, AppError::Validation(_)));

    // 更新别名值。
    let updated = ctx
        .save_codex_alias(
            &book_id,
            CodexAliasInput {
                id: Some(alias.id.clone()),
                entity_id: entity_id.clone(),
                alias: "沈大侠".to_string(),
            },
        )
        .expect("更新别名");
    assert_eq!(updated.alias, "沈大侠");

    ctx.delete_codex_alias(&alias.id).expect("删除别名");
    // 实体名本身也是一条别名（0007 起），这里只断言登记的别名已删。
    let remaining = ctx
        .codex_aliases(&book_id)
        .expect("列别名")
        .into_iter()
        .filter(|item| item.alias == "沈先生" || item.alias == "沈大侠")
        .count();
    assert_eq!(remaining, 0);
}

#[test]
fn fact_save_list_delete_and_length_limit() {
    let (ctx, book_id, ch1_id, _, entity_id) = fixture();
    let fact = ctx
        .save_codex_fact(
            &book_id,
            CodexFactInput {
                id: None,
                entity_id: Some(entity_id.clone()),
                text: "沈砚佩一柄青铜短剑".to_string(),
                facet: "detail".to_string(),
                slot: None,
                limits: None,
                from_chapter_id: Some(ch1_id.clone()),
                to_chapter_id: None,
                evidence: None,
                locked: false,
                is_pinned: false,
            },
        )
        .expect("保存事实");
    assert_eq!(fact.from_chapter_id.as_deref(), Some(ch1_id.as_str()));
    assert_eq!(fact.origin, "manual");
    assert!(ctx.codex_facts(&book_id).expect("列事实").iter().any(|item| item.id == fact.id));

    // 81 字普通事实返回校验错误。
    let err = ctx
        .save_codex_fact(
            &book_id,
            CodexFactInput {
                id: None,
                entity_id: None,
                text: "字".repeat(201),
                facet: "detail".to_string(),
                slot: None,
                limits: None,
                from_chapter_id: None,
                to_chapter_id: None,
                evidence: None,
                locked: false,
                is_pinned: false,
            },
        )
        .expect_err("201 字事实应被拒绝");
    assert!(matches!(err, AppError::Validation(_)));

    ctx.delete_codex_fact(&fact.id).expect("删除事实");
    assert!(ctx.codex_facts(&book_id).expect("列事实").is_empty());
}

#[test]
fn state_save_list_delete_replaces_same_key() {
    let (ctx, book_id, ch1_id, ch2_id, entity_id) = fixture();
    let first = ctx
        .save_codex_state(
            &book_id,
            CodexStateInput {
                id: None,
                entity_id: entity_id.clone(),
                key: "location".to_string(),
                value: Some("客栈".to_string()),
                from_chapter_id: Some(ch1_id.clone()),
                to_chapter_id: None,
                evidence: None,
                locked: false,
            },
        )
        .expect("保存状态 1");
    let second = ctx
        .save_codex_state(
            &book_id,
            CodexStateInput {
                id: None,
                entity_id: entity_id.clone(),
                key: "location".to_string(),
                value: Some("荒宅".to_string()),
                from_chapter_id: Some(ch2_id.clone()),
                to_chapter_id: None,
                evidence: None,
                locked: false,
            },
        )
        .expect("保存状态 2");

    // 同类替换：旧记录关在前一章（ch1），第 2 章起不再生效。
    let old = ctx
        .store()
        .with_conn(|conn| Ok(codex::find_state(conn, &first.id)?.expect("旧状态")))
        .expect("查旧状态");
    assert_eq!(old.to_chapter_id.as_deref(), Some(ch1_id.as_str()));
    let list = ctx.codex_states(&book_id).expect("列状态");
    assert_eq!(list.len(), 2);
    assert!(list.iter().any(|item| item.id == second.id));

    ctx.delete_codex_state(&first.id).expect("删除状态");
    let list = ctx.codex_states(&book_id).expect("列状态");
    assert_eq!(list.len(), 1);
    ctx.delete_codex_state(&second.id).expect("删除状态 2");
    assert!(ctx.codex_states(&book_id).expect("列状态").is_empty());
}

#[test]
fn thread_save_list_delete() {
    let (ctx, book_id, ch1_id, _, entity_id) = fixture();
    let thread = ctx
        .save_codex_thread(
            &book_id,
            CodexThreadInput {
                id: None,
                kind: "foreshadow".to_string(),
                title: "青铜钥匙".to_string(),
                summary: Some("钥匙缺口指向的地窖".to_string()),
                parties: Some(vec![entity_id.clone()]),
                planted_chapter_id: Some(ch1_id.clone()),
                due_chapter_id: None,
                status: "open".to_string(),
                last_beat_chapter_id: None,
                delivered_chapter_id: None,
                beats: None,
            },
        )
        .expect("保存剧情线");
    assert_eq!(thread.parties, vec![entity_id.clone()]);
    assert!(ctx.codex_threads(&book_id).expect("列剧情线").iter().any(|item| item.id == thread.id));

    ctx.delete_codex_thread(&thread.id).expect("删除剧情线");
    assert!(ctx.codex_threads(&book_id).expect("列剧情线").is_empty());
}

#[test]
fn timeline_save_and_list() {
    let (ctx, book_id, ch1_id, _, _) = fixture();
    let timeline = ctx
        .save_codex_timeline(
            &book_id,
            CodexTimelineInput {
                chapter_id: Some(ch1_id.clone()),
                chapter_no: None,
                story_time: Some("第三日".to_string()),
                events: Some("[{\"title\":\"雪夜来客\"}]".to_string()),
                outcome: Some("钥匙到手".to_string()),
            },
        )
        .expect("保存时间线");
    assert_eq!(timeline.story_time, "第三日");
    let list = ctx.codex_timeline(&book_id).expect("列时间线");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].chapter_id, Some(ch1_id.clone()));

    // 章节还不存在时按章号预埋：不要求章节已存在，列表里是独立的一行。
    ctx.save_codex_timeline(
        &book_id,
        CodexTimelineInput {
            chapter_id: None,
            chapter_no: Some(15),
            story_time: Some("十年后".to_string()),
            events: Some(r#"["时知微登场"]"#.to_string()),
            outcome: Some("不可逆变化".to_string()),
        },
    )
    .expect("预埋时间线");
    let list = ctx.codex_timeline(&book_id).expect("列时间线");
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].chapter_id, None, "预埋行没有章节");
    assert_eq!(list[1].chapter_no, 15);
    assert_eq!(list[1].story_time, "十年后");

    // 同章再存是覆盖（upsert）。
    ctx.save_codex_timeline(
        &book_id,
        CodexTimelineInput {
            chapter_id: Some(ch1_id.clone()),
            chapter_no: None,
            story_time: Some("第四日".to_string()),
            events: None,
            outcome: None,
        },
    )
    .expect("覆盖时间线");
    let list = ctx.codex_timeline(&book_id).expect("列时间线");
    assert_eq!(list.len(), 2, "同章仍是一行（预埋行另算）");
    assert_eq!(list[0].story_time, "第四日");
}

#[test]
fn knowledge_gated_by_options_and_crud() {
    let (ctx, book_id, ch1_id, _, entity_id) = fixture();
    // 默认关闭：知情列表为空（即使库里有数据）。
    let saved = ctx
        .save_codex_knowledge(
            &book_id,
            CodexKnowledgeInput {
                id: None,
                knower_id: entity_id.clone(),
                target_type: "fact".to_string(),
                target_id: "f1".to_string(),
                learned_chapter_id: Some(ch1_id.clone()),
                how: "seen".to_string(),
            },
        )
        .expect("保存知情");
    assert!(
        ctx.codex_knowledge(&book_id).expect("列知情").is_empty(),
        "knowledge_enabled 关闭时知情列表为空"
    );

    // 打开开关后可见。
    let options = ctx
        .save_codex_options(
            &book_id,
            CodexOptionsInput {
                knowledge_enabled: true,
            },
        )
        .expect("开启知情开关");
    assert!(options.knowledge_enabled);
    let list = ctx.codex_knowledge(&book_id).expect("列知情");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, saved.id);

    ctx.delete_codex_knowledge(&saved.id).expect("删除知情");
    assert!(ctx.codex_knowledge(&book_id).expect("列知情").is_empty());

    // 再关掉：列表重新为空。
    ctx.save_codex_options(
        &book_id,
        CodexOptionsInput {
            knowledge_enabled: false,
        },
    )
    .expect("关闭知情开关");
    assert!(ctx.codex_options(&book_id).expect("读选项").knowledge_enabled == false);
}

#[test]
fn chapter_summary_save_read_and_limit() {
    let (ctx, book_id, ch1_id, _, _) = fixture();
    let summary = ctx
        .save_codex_chapter_summary(
            &book_id,
            CodexChapterSummaryInput {
                chapter_id: ch1_id.clone(),
                summary: "沈砚在雪夜捡到半枚青铜钥匙".to_string(),
                ending_mood: Some("不安".to_string()),
                threads_touched: None,
            },
        )
        .expect("保存章摘要");
    let read = ctx
        .codex_chapter_summary(&ch1_id)
        .expect("读章摘要")
        .expect("章摘要存在");
    assert_eq!(read.summary, summary.summary);
    assert_eq!(read.ending_mood, "不安");

    // 801 字章摘要返回校验错误。
    let err = ctx
        .save_codex_chapter_summary(
            &book_id,
            CodexChapterSummaryInput {
                chapter_id: ch1_id.clone(),
                summary: "摘".repeat(801),
                ending_mood: None,
                threads_touched: None,
            },
        )
        .expect_err("801 字章摘要应被拒绝");
    assert!(matches!(err, AppError::Validation(_)));
}

#[test]
fn volume_plan_save_list_delete() {
    let (ctx, book_id, ch1_id, ch2_id, _) = fixture();
    let plan = ctx
        .save_codex_volume_plan(
            &book_id,
            CodexVolumePlanInput {
                id: None,
                title: "第一卷：入城".to_string(),
                from_chapter_id: Some(ch1_id.clone()),
                to_chapter_id: Some(ch2_id.clone()),
                goal: Some("查明钥匙来历".to_string()),
                planned_ending: None,
                tone: Some("冷峻".to_string()),
            },
        )
        .expect("保存卷计划");
    assert!(ctx
        .codex_volume_plans(&book_id)
        .expect("列卷计划")
        .iter()
        .any(|item| item.id == plan.id));

    ctx.delete_codex_volume_plan(&plan.id).expect("删除卷计划");
    assert!(ctx.codex_volume_plans(&book_id).expect("列卷计划").is_empty());
}

#[test]
fn chapter_plan_save_and_read_by_chapter() {
    let (ctx, book_id, ch1_id, _, entity_id) = fixture();
    ctx.save_codex_chapter_plan(
            &book_id,
            CodexChapterPlanInput {
                chapter_id: ch1_id.clone(),
                intent: Some("引入钥匙".to_string()),
                goal: Some("捡到钥匙".to_string()),
                cast: Some(vec![entity_id.clone()]),
                location_id: None,
                threads: None,
                ending_mood: Some("不安".to_string()),
                conflicts: None,
                beats: None,
                constraints: None,
            },
        )
        .expect("保存作战图");
    let read = ctx
        .codex_chapter_plan(&ch1_id)
        .expect("读作战图")
        .expect("作战图存在");
    assert_eq!(read.goal, "捡到钥匙");
    assert_eq!(read.cast, vec![entity_id.clone()]);

    // 覆盖：同章仍是一行。
    ctx.save_codex_chapter_plan(
        &book_id,
        CodexChapterPlanInput {
            chapter_id: ch1_id.clone(),
            intent: Some("改为雨夜".to_string()),
            goal: None,
            cast: None,
            location_id: None,
            threads: None,
            ending_mood: None,
            conflicts: None,
            beats: None,
            constraints: None,
        },
    )
    .expect("覆盖作战图");
    let read = ctx
        .codex_chapter_plan(&ch1_id)
        .expect("读作战图")
        .expect("作战图存在");
    assert_eq!(read.intent, "改为雨夜");
    assert_eq!(read.goal, "捡到钥匙", "未给字段沿用现值");
}

#[test]
fn style_profile_and_samples() {
    let (ctx, book_id, _, _, _) = fixture();
    // 档案：没有时返回空。
    assert!(ctx.codex_style_profile(&book_id).expect("读档案").is_none());
    let profile = ctx
        .save_codex_style_profile(
            &book_id,
            CodexStyleProfileInput {
                banned_words: Some(vec!["顿时".to_string()]),
                must_keep: None,
                character_voice: Some(vec![CodexCharacterVoice {
                    entity_id: None,
                    style: "短句".to_string(),
                    catchphrase: "有意思".to_string(),
                }]),
            },
        )
        .expect("保存档案");
    assert_eq!(profile.banned_words, vec!["顿时".to_string()]);

    // 样章：801 字拒绝（上限 800）；启用第 2 段返回校验错误。
    let err = ctx
        .save_codex_style_sample(
            &book_id,
            CodexStyleSampleInput {
                id: None,
                text: "样".repeat(801),
                source_chapter_id: None,
                active: false,
            },
        )
        .expect_err("801 字样章应被拒绝");
    assert!(matches!(err, AppError::Validation(_)));

    let first = ctx
        .save_codex_style_sample(
            &book_id,
            CodexStyleSampleInput {
                id: None,
                text: "雪落下来的时候，沈砚正把钥匙按进掌心。".to_string(),
                source_chapter_id: None,
                active: true,
            },
        )
        .expect("保存样章 1");
    let err = ctx
        .save_codex_style_sample(
            &book_id,
            CodexStyleSampleInput {
                id: None,
                text: "另一段样章。".to_string(),
                source_chapter_id: None,
                active: true,
            },
        )
        .expect_err("启用第 2 段样章应被拒绝");
    assert!(matches!(err, AppError::Validation(_)));

    let list = ctx.codex_style_samples(&book_id).expect("列样章");
    assert_eq!(list.len(), 1);
    assert!(list[0].active);

    // 非激活样章可以并存；随后启用它也拒绝（需先停用当前启用段）。
    let second = ctx
        .save_codex_style_sample(
            &book_id,
            CodexStyleSampleInput {
                id: None,
                text: "另一段样章。".to_string(),
                source_chapter_id: None,
                active: false,
            },
        )
        .expect("保存样章 2");
    ctx.delete_codex_style_sample(&first.id).expect("删除样章 1");
    ctx.delete_codex_style_sample(&second.id).expect("删除样章 2");
    assert!(ctx.codex_style_samples(&book_id).expect("列样章").is_empty());
}

#[test]
fn legacy_style_entries_are_listed() {
    let (ctx, book_id, _, _, entity_id) = fixture();
    // 0007 迁移不搬文风条目：手工建一条 kind = style 的条目验证只读列出。
    ctx.save_codex_entry(
        &book_id,
        CodexEntryInput {
            id: None,
            entity_id: Some(entity_id.clone()),
            kind: "style".to_string(),
            title: "文风".to_string(),
            content: Some("冷峻克制，短句为主".to_string()),
            is_pinned: false,
            from_chapter: None,
            to_chapter: None,
        },
    )
    .expect("建文风条目");
    let legacy = ctx.codex_legacy_style_entries(&book_id).expect("列旧文风条目");
    assert_eq!(legacy.len(), 1);
    assert_eq!(legacy[0].kind, "style");
}

#[test]
fn entity_round_trips_new_fields() {
    let (ctx, book_id, _, _, entity_id) = fixture();
    let updated = ctx
        .save_codex_entity(
            &book_id,
            CodexEntityInput {
                id: Some(entity_id.clone()),
                category: "character".to_string(),
                name: "沈砚".to_string(),
                aliases: vec![],
                summary: Some("追查青铜钥匙的主角".to_string()),
                status: None,
                is_pinned: false,
                bio: Some("家住城南，幼年随父习剑".to_string()),
                image_ref: None,
                prototype: Some("某个历史人物".to_string()),
                faction_id: None,
                locked_fields: Some(vec!["name".to_string()]),
                last_chapter: None,
            },
        )
        .expect("更新实体");
    assert_eq!(updated.bio, "家住城南，幼年随父习剑");
    assert_eq!(updated.prototype, "某个历史人物");
    assert_eq!(updated.locked_fields, "[\"name\"]");
}

#[test]
fn proposal_payloads_materialize_into_ledger() {
    let (ctx, book_id, ch1_id, ch2_id, entity_id) = fixture();

    // Fact：带 evidence 物化进事实账，章号换章节 id。
    materialize_ok(
        &ctx,
        &book_id,
        &CodexProposalPayload::Fact {
            entity_name: "沈砚".to_string(),
            text: "佩一柄青铜短剑".to_string(),
            facet: "detail".to_string(),
            slot: Some("weapon".to_string()),
            from_chapter: 1,
            evidence: "剑鞘里的短剑泛着青光".to_string(),
        },
    );
    let facts = ctx.codex_facts(&book_id).expect("列事实");
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].from_chapter_id.as_deref(), Some(ch1_id.as_str()));
    assert_eq!(facts[0].evidence, "剑鞘里的短剑泛着青光");

    // FactClose：关到第 2 章。
    materialize_ok(
        &ctx,
        &book_id,
        &CodexProposalPayload::FactClose {
            entity_name: "沈砚".to_string(),
            text: "佩一柄青铜短剑".to_string(),
            to_chapter: 2,
            evidence: String::new(),
        },
    );
    let facts = ctx.codex_facts(&book_id).expect("列事实");
    assert_eq!(facts[0].to_chapter_id.as_deref(), Some(ch2_id.as_str()));

    // State：同 key 推进由物化自动关闭旧记录。
    materialize_ok(
        &ctx,
        &book_id,
        &CodexProposalPayload::State {
            entity_name: "沈砚".to_string(),
            key: "goal".to_string(),
            value: "查明钥匙来历".to_string(),
            from_chapter: 1,
            evidence: "他决定去地窖".to_string(),
        },
    );
    let states = ctx.codex_states(&book_id).expect("列状态");
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].key, "goal");

    // Thread：parties 用实体名，物化解析成 id。
    materialize_ok(
        &ctx,
        &book_id,
        &CodexProposalPayload::Thread {
            kind: "foreshadow".to_string(),
            title: "青铜钥匙".to_string(),
            summary: "缺口指向地窖".to_string(),
            parties: vec!["沈砚".to_string()],
            planted_chapter: 1,
            evidence: "钥匙缺口与记忆重合".to_string(),
        },
    );
    let threads = ctx.codex_threads(&book_id).expect("列剧情线");
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].parties, vec![entity_id.clone()]);

    // ThreadBeat：追加一拍，状态 open → advancing，最近推进章更新。
    materialize_ok(
        &ctx,
        &book_id,
        &CodexProposalPayload::ThreadBeat {
            title: "青铜钥匙".to_string(),
            chapter: 2,
            note: "钥匙在灯下露出暗记".to_string(),
            evidence: "暗记浮出".to_string(),
        },
    );
    let threads = ctx.codex_threads(&book_id).expect("列剧情线");
    assert_eq!(threads[0].status, "advancing");
    assert_eq!(threads[0].last_beat_chapter_id.as_deref(), Some(ch2_id.as_str()));
    assert_eq!(threads[0].beats.len(), 1);
    assert_eq!(threads[0].beats[0].chapter_id.as_deref(), Some(ch2_id.as_str()));

    // Summary：章号换章节 id，threads_touched 标题解析成 id。
    materialize_ok(
        &ctx,
        &book_id,
        &CodexProposalPayload::Summary {
            chapter: 1,
            summary: "沈砚捡到半枚青铜钥匙".to_string(),
            ending_mood: "不安".to_string(),
            threads_touched: vec!["青铜钥匙".to_string()],
            evidence: "雪光落在窗棂上".to_string(),
        },
    );
    let summary = ctx
        .codex_chapter_summary(&ch1_id)
        .expect("读章摘要")
        .expect("章摘要存在");
    assert_eq!(summary.threads_touched, vec![threads[0].id.clone()]);
}
