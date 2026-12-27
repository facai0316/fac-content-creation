//! 03 阶段上下文装配器验收：分层选取规则、预算压缩保底线与提示结构。

use writers_core::agent::{build_generation_messages, ChapterContext, TAIL_CHARS};
use writers_core::codex::budget::{BUDGET_FACTS, STALE_CONFLICT_CHAPTERS};
use writers_core::commands::AppContext;
use writers_core::shared::dto::*;
use writers_core::store::Store;

fn ctx_in_memory() -> AppContext {
    AppContext::from_parts(
        Store::open_in_memory().expect("内存库初始化"),
        std::sync::Arc::new(writers_core::llm::secrets::MemorySecretStore::default()),
        std::env::temp_dir(),
    )
}

/// 建书（自带第 1 章）+ 补到 8 章，返回 (ctx, book_id, 各章 id)。
fn fixture() -> (AppContext, String, Vec<String>) {
    let ctx = ctx_in_memory();
    let book = ctx
        .create_book(BookInput {
            id: None,
            title: "长夜将明".to_string(),
            subtitle: None,
            synopsis: Some("民国背景，主角沈砚追查一枚青铜钥匙。".to_string()),
        })
        .expect("建书");
    let mut chapters = vec![ctx.chapters(&book.id).expect("列章").remove(0).id];
    for index in 1..8 {
        let chapter = ctx
            .create_chapter(&book.id, Some(format!("第{}章", index + 1)))
            .expect("建章");
        chapters.push(chapter.id);
    }
    (ctx, book.id, chapters)
}

fn entity(ctx: &AppContext, book_id: &str, name: &str, aliases: Vec<&str>) -> String {
    let id = ctx
        .save_codex_entity(
            book_id,
            CodexEntityInput {
                id: None,
                category: "character".to_string(),
                name: name.to_string(),
                aliases: Vec::new(),
                summary: Some(format!("{name}的一句话简介")).into(),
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
        .expect("建实体")
        .id;
    // 检索别名以 codex_alias 为准，逐条登记。
    for alias in aliases {
        ctx.save_codex_alias(
            book_id,
            CodexAliasInput {
                id: None,
                entity_id: id.clone(),
                alias: alias.to_string(),
            },
        )
        .expect("登记别名");
    }
    id
}

fn fact(
    ctx: &AppContext,
    book_id: &str,
    entity_id: Option<&str>,
    text: &str,
    facet: &str,
    from_chapter_id: Option<&str>,
) -> CodexFactDto {
    ctx.save_codex_fact(
        book_id,
        CodexFactInput {
            id: None,
            entity_id: entity_id.map(str::to_string),
            text: text.to_string(),
            facet: facet.to_string(),
            slot: None,
            limits: None,
            from_chapter_id: from_chapter_id.map(str::to_string),
            to_chapter_id: None,
            evidence: None,
            locked: false,
            is_pinned: false,
        },
    )
    .expect("存事实")
}

fn state(
    ctx: &AppContext,
    book_id: &str,
    entity_id: &str,
    key: &str,
    value: &str,
    from_chapter_id: Option<&str>,
) -> CodexStateDto {
    ctx.save_codex_state(
        book_id,
        CodexStateInput {
            id: None,
            entity_id: entity_id.to_string(),
            key: key.to_string(),
            value: Some(value.to_string()),
            from_chapter_id: from_chapter_id.map(str::to_string),
            to_chapter_id: None,
            evidence: None,
            locked: false,
        },
    )
    .expect("存状态")
}

fn plan(
    ctx: &AppContext,
    book_id: &str,
    chapter_id: &str,
    cast: Vec<String>,
    threads: Vec<String>,
) {
    ctx.save_codex_chapter_plan(
        book_id,
        CodexChapterPlanInput {
            chapter_id: chapter_id.to_string(),
            intent: Some("接上前章".to_string()),
            goal: Some("推进主线".to_string()),
            cast: Some(cast),
            location_id: None,
            threads: Some(threads),
            ending_mood: Some("紧张".to_string()),
            conflicts: None,
            beats: None,
            constraints: None,
        },
    )
    .expect("存作战图");
}

/// 第 5 章只出现第 5 章有效的事实与状态；第 8 章才生效的不出现。
#[test]
fn brief_only_contains_facts_valid_at_current_chapter() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    fact(
        &ctx, &book_id, Some(&shen), "沈砚佩一柄青铜短剑", "detail",
        Some(&chapters[0]),
    );
    fact(
        &ctx, &book_id, Some(&shen), "沈砚学会了剑气外放", "ability",
        Some(&chapters[7]),
    );
    state(&ctx, &book_id, &shen, "goal", "查清钥匙下落", Some(&chapters[0]));
    plan(&ctx, &book_id, ch5, vec![shen.clone()], vec![]);

    let preview = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚")
        .expect("装配");
    let group = &preview.brief.facts[0];
    assert!(group
        .facts
        .iter()
        .any(|fact| fact.text == "沈砚佩一柄青铜短剑"));
    assert!(!group
        .facts
        .iter()
        .any(|fact| fact.text == "沈砚学会了剑气外放"));
    assert!(group
        .states
        .iter()
        .any(|state| state.value == "查清钥匙下落"));
}

/// 正文尾部提到、但作战图没有点名的实体，其事实进入「本章相关事实」。
#[test]
fn tail_mentioned_entity_enters_facts() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    let lu = entity(&ctx, &book_id, "陆昭", vec![]);
    plan(&ctx, &book_id, ch5, vec![shen], vec![]);
    fact(
        &ctx, &book_id, Some(&lu), "陆昭守着城西当铺", "detail",
        Some(&chapters[0]),
    );

    let preview = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚在当铺找到了陆昭")
        .expect("装配");
    let names: Vec<&str> = preview.brief.facts.iter().map(|g| g.name.as_str()).collect();
    assert!(names.contains(&"陆昭"), "尾部提到的实体应进分组：{names:?}");
    let lu_group = preview
        .brief
        .facts
        .iter()
        .find(|g| g.name == "陆昭")
        .expect("陆昭分组");
    assert!(lu_group
        .facts
        .iter()
        .any(|fact| fact.text == "陆昭守着城西当铺"));
}

/// 第 5 章新生效的状态出现在「本章刚发生变化」里，同一 key 的旧状态不出现。
#[test]
fn fresh_state_replaces_old_in_current_chapter() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    state(&ctx, &book_id, &shen, "goal", "寻找地图", Some(&chapters[0]));
    state(&ctx, &book_id, &shen, "goal", "查清钥匙下落", Some(ch5));
    plan(&ctx, &book_id, ch5, vec![shen], vec![]);

    let preview = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚")
        .expect("装配");
    assert!(preview
        .brief
        .fresh
        .iter()
        .any(|line| line.contains("查清钥匙下落")));
    let group = &preview.brief.facts[0];
    assert_eq!(
        group
            .states
            .iter()
            .filter(|state| state.key == "goal")
            .count(),
        1,
        "同 key 只留最新一条"
    );
    assert_eq!(group.states[0].value, "查清钥匙下落");
    assert!(!group.states.iter().any(|state| state.value == "寻找地图"));
}

/// 秘密关系在相关剧情线不在作战图时不进入结果。
#[test]
fn secret_relation_gated_by_plan_threads() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    let gu = entity(&ctx, &book_id, "顾青", vec![]);
    let secret = ctx
        .save_codex_relation(
            &book_id,
            CodexRelationInput {
                id: None,
                from_id: shen.clone(),
                to_id: gu.clone(),
                relation: "密约".to_string(),
                kind: "social".to_string(),
                note: None,
                from_chapter: Some(1),
                from_chapter_id: Some(chapters[0].clone()),
                to_chapter_id: None,
                is_secret: true,
            locked: None,
                evidence: None,
            },
        )
        .expect("存秘密关系");
    plan(&ctx, &book_id, ch5, vec![shen.clone(), gu.clone()], vec![]);

    let without = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚与顾青")
        .expect("装配");
    assert!(without
        .brief
        .facts
        .iter()
        .all(|g| g.relations.iter().all(|r| !r.is_secret)));

    // 相关剧情线（parties 同时包含两端）进作战图后注入。
    let thread = ctx
        .save_codex_thread(
            &book_id,
            CodexThreadInput {
                id: None,
                kind: "conflict".to_string(),
                title: "密约败露的危机".to_string(),
                summary: None,
                parties: Some(vec![shen.clone(), gu.clone()]),
                planted_chapter_id: None,
                due_chapter_id: None,
                status: "open".to_string(),
                last_beat_chapter_id: None,
                delivered_chapter_id: None,
                beats: None,
            },
        )
        .expect("存剧情线");
    plan(&ctx, &book_id, ch5, vec![shen, gu], vec![thread.id]);
    let with = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚与顾青")
        .expect("装配");
    assert!(with.brief.facts.iter().any(|group| group
        .relations
        .iter()
        .any(|relation| relation.id == secret.id && relation.is_secret)));
}

/// knowledge_enabled 关闭时没有「知情边界」段。
#[test]
fn knowledge_disabled_omits_boundary() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    plan(&ctx, &book_id, ch5, vec![shen.clone()], vec![]);
    let fact = fact(
        &ctx, &book_id, Some(&shen), "顾青是内应", "detail",
        Some(&chapters[0]),
    );
    ctx.save_codex_knowledge(
        &book_id,
        CodexKnowledgeInput {
            id: None,
            knower_id: shen.clone(),
            target_type: "fact".to_string(),
            target_id: fact.id,
            learned_chapter_id: Some(chapters[1].clone()),
            how: "told".to_string(),
        },
    )
    .expect("存知情");

    let preview = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚")
        .expect("装配");
    assert!(preview.brief.knowledge.known.is_empty());
    assert!(preview.brief.knowledge.unknown.is_empty());

    // 开启后：已知情 + 尚不知情（同一事实只标记了沈砚知道）。
    ctx.save_codex_options(
        &book_id,
        CodexOptionsInput {
            knowledge_enabled: true,
        },
    )
    .expect("开启知情");
    let enabled = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚")
        .expect("装配");
    assert!(enabled
        .brief
        .knowledge
        .known
        .iter()
        .any(|line| line.who == "沈砚" && line.target.contains("顾青是内应")));
}

/// 开启知情后，秘密关系列出尚不知情的相关出场人物。
#[test]
fn knowledge_unknown_lists_present_characters() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    let gu = entity(&ctx, &book_id, "顾青", vec![]);
    let lu = entity(&ctx, &book_id, "陆昭", vec![]);
    ctx.save_codex_relation(
        &book_id,
        CodexRelationInput {
            id: None,
            from_id: shen.clone(),
            to_id: gu.clone(),
            relation: "密约".to_string(),
            kind: "social".to_string(),
            note: None,
            from_chapter: Some(1),
            from_chapter_id: Some(chapters[0].clone()),
            to_chapter_id: None,
            is_secret: true,
            locked: None,
            evidence: None,
        },
    )
    .expect("存秘密关系");
    let thread = ctx
        .save_codex_thread(
            &book_id,
            CodexThreadInput {
                id: None,
                kind: "conflict".to_string(),
                title: "密约败露的危机".to_string(),
                summary: None,
                parties: Some(vec![shen.clone(), gu.clone()]),
                planted_chapter_id: None,
                due_chapter_id: None,
                status: "open".to_string(),
                last_beat_chapter_id: None,
                delivered_chapter_id: None,
                beats: None,
            },
        )
        .expect("存剧情线");
    plan(&ctx, &book_id, ch5, vec![shen, gu, lu], vec![thread.id]);
    ctx.save_codex_options(
        &book_id,
        CodexOptionsInput {
            knowledge_enabled: true,
        },
    )
    .expect("开启知情");

    let preview = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚 顾青 陆昭")
        .expect("装配");
    assert!(preview
        .brief
        .knowledge
        .unknown
        .iter()
        .any(|line| line.who == "陆昭" && line.target.contains("密约")));
    assert!(!preview
        .brief
        .knowledge
        .unknown
        .iter()
        .any(|line| line.target.contains("陆昭")));
}

/// 实体只以别名出现在正文尾部时，仍能被识别为出场实体。
#[test]
fn alias_only_mention_is_recognized() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    let gu = entity(&ctx, &book_id, "顾青", vec!["青姐"]);
    plan(&ctx, &book_id, ch5, vec![], vec![]);
    fact(
        &ctx, &book_id, Some(&gu), "顾青管着城南的情报网", "detail",
        Some(&chapters[0]),
    );

    let preview = ctx
        .assemble_brief(&book_id, ch5, "第5章 青姐递来一封信")
        .expect("装配");
    assert!(preview
        .brief
        .facts
        .iter()
        .any(|group| group.entity_id == gu));
}

/// 到期伏笔与超过 20 章未推进的矛盾进入待处理剧情线。
#[test]
fn pending_threads_select_due_and_stale() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    let due = ctx
        .save_codex_thread(
            &book_id,
            CodexThreadInput {
                id: None,
                kind: "foreshadow".to_string(),
                title: "青铜钥匙的来历".to_string(),
                summary: Some("第 3 章埋下".to_string()),
                parties: None,
                planted_chapter_id: Some(chapters[2].clone()),
                due_chapter_id: Some(ch5.clone()),
                status: "open".to_string(),
                last_beat_chapter_id: None,
                delivered_chapter_id: None,
                beats: None,
            },
        )
        .expect("存到期伏笔");

    // 到期伏笔入选；未到期的伏笔不入选。
    let preview = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚")
        .expect("装配");
    let ids: Vec<&str> = preview.brief.threads.iter().map(|t| t.id.as_str()).collect();
    assert!(ids.contains(&due.id.as_str()), "到期伏笔应入选");

    // 超过 20 章未推进的矛盾入选：补建到第 22 章，矛盾停在第 1 章。
    let mut last = chapters.last().expect("最后一章").clone();
    for _ in 0..14 {
        last = ctx
            .create_chapter(&book_id, Some("补章".to_string()))
            .expect("建章")
            .id;
    }
    let stale = ctx
        .save_codex_thread(
            &book_id,
            CodexThreadInput {
                id: None,
                kind: "conflict".to_string(),
                title: "师门旧怨".to_string(),
                summary: Some("第 1 章的冲突".to_string()),
                parties: None,
                planted_chapter_id: Some(chapters[0].clone()),
                due_chapter_id: None,
                status: "open".to_string(),
                last_beat_chapter_id: Some(chapters[0].clone()),
                delivered_chapter_id: None,
                beats: None,
            },
        )
        .expect("存长期矛盾");
    let fresh_conflict = ctx
        .save_codex_thread(
            &book_id,
            CodexThreadInput {
                id: None,
                kind: "conflict".to_string(),
                title: "新近的争执".to_string(),
                summary: Some("上一章刚起".to_string()),
                parties: None,
                planted_chapter_id: Some(last.clone()),
                due_chapter_id: None,
                status: "open".to_string(),
                last_beat_chapter_id: None,
                delivered_chapter_id: None,
                beats: None,
            },
        )
        .expect("存新矛盾");
    let preview = ctx
        .assemble_brief(&book_id, &last, "第22章 沈砚")
        .expect("装配");
    let ids: Vec<&str> = preview.brief.threads.iter().map(|t| t.id.as_str()).collect();
    assert!(
        ids.contains(&stale.id.as_str()),
        "超过 {STALE_CONFLICT_CHAPTERS} 章未推进的矛盾应入选"
    );
    assert!(!(ids.contains(&fresh_conflict.id.as_str())), "新近矛盾不应入选");
}

/// 60 条事实的实体：token 超预算被压缩，被裁条目出现在 dropped，
/// 身份事实与当前状态仍在结果中。
#[test]
fn compression_keeps_identity_and_state_floor() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    fact(
        &ctx, &book_id, Some(&shen), "沈砚是前朝遗孤，身上背着复国的旧债与血仇", "identity",
        Some(&chapters[0]),
    );
    for index in 0..60 {
        fact(
            &ctx,
            &book_id,
            Some(&shen),
            &format!(
                "沈砚在第{index}次停留的长夜里反复核对半张地图上的河道走向，\
                 他总在雨天检查袖口的暗袋，确认那枚青铜钥匙仍留在原来的夹层。"
            ),
            "detail",
            Some(&chapters[0]),
        );
    }
    state(&ctx, &book_id, &shen, "goal", "查清钥匙下落", Some(&chapters[0]));
    plan(&ctx, &book_id, ch5, vec![shen], vec![]);

    let preview = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚")
        .expect("装配");
    assert!(
        preview.tokens.facts <= BUDGET_FACTS,
        "本章相关事实应压到预算内：{} > {BUDGET_FACTS}",
        preview.tokens.facts
    );
    assert!(!preview.dropped.is_empty(), "被裁条目应记录进 dropped");
    let group = &preview.brief.facts[0];
    assert!(group
        .facts
        .iter()
        .any(|fact| fact.facet == "identity"),
        "保底身份事实应在结果中");
    assert!(group
        .states
        .iter()
        .any(|state| state.value == "查清钥匙下落"),
        "当前状态应在结果中");
}

/// 前情：上一章摘要与情绪落点、卷目标与基调都进 Recap。
#[test]
fn recap_collects_previous_summary_and_volume() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    ctx.save_codex_chapter_summary(
        &book_id,
        CodexChapterSummaryInput {
            chapter_id: chapters[3].clone(),
            summary: "沈砚在旧宅拿到半张地图。".to_string(),
            ending_mood: Some("疑云渐起".to_string()),
            threads_touched: None,
        },
    )
    .expect("存章摘要");
    ctx.save_codex_volume_plan(
        &book_id,
        CodexVolumePlanInput {
            id: None,
            title: "第一卷".to_string(),
            from_chapter_id: Some(chapters[0].clone()),
            to_chapter_id: Some(chapters[7].clone()),
            goal: Some("查明钥匙来历".to_string()),
            planned_ending: None,
            tone: Some("克制的悬疑".to_string()),
        },
    )
    .expect("存卷计划");
    plan(&ctx, &book_id, ch5, vec![], vec![]);

    let preview = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚")
        .expect("装配");
    let recap = &preview.brief.recap;
    assert_eq!(
        recap.previous_summary.as_deref(),
        Some("沈砚在旧宅拿到半张地图。")
    );
    assert_eq!(recap.previous_mood.as_deref(), Some("疑云渐起"));
    assert_eq!(recap.volume_goal.as_deref(), Some("查明钥匙来历"));
    assert_eq!(recap.volume_tone.as_deref(), Some("克制的悬疑"));
}

/// 基石事实：钉选条目进入 cornerstone。
#[test]
fn pinned_facts_form_cornerstone() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    let pinned = fact(
        &ctx, &book_id, None, "故事发生在架空王朝大梁", "rule",
        Some(&chapters[0]),
    );
    ctx.store()
        .with_conn(|conn| {
            use rusqlite::params;
            conn.execute(
                "UPDATE codex_fact SET is_pinned = 1 WHERE id = ?1",
                params![pinned.id],
            )?;
            Ok(())
        })
        .expect("钉选事实");
    plan(&ctx, &book_id, ch5, vec![], vec![]);

    let preview = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚")
        .expect("装配");
    assert!(preview
        .brief
        .cornerstone
        .iter()
        .any(|fact| fact.text == "故事发生在架空王朝大梁"));
}

/// 续写生成的消息顺序与提示结构一致。
#[test]
fn generation_messages_follow_structure() {
    let (ctx, book_id, chapters) = fixture();
    let ch5 = &chapters[4];
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    fact(
        &ctx, &book_id, Some(&shen), "沈砚佩一柄青铜短剑", "detail",
        Some(&chapters[0]),
    );
    state(&ctx, &book_id, &shen, "goal", "查清钥匙下落", Some(&chapters[0]));
    plan(&ctx, &book_id, ch5, vec![shen.clone()], vec![]);
    let preview = ctx
        .assemble_brief(&book_id, ch5, "第5章 沈砚")
        .expect("装配");

    let content = "沈砚推门进来，肩上还带着雪。".repeat(10);
    let context = ChapterContext {
        book_title: "长夜将明".to_string(),
        synopsis: Some("民国背景，主角沈砚追查一枚青铜钥匙。".to_string()),
        chapter_title: "雪夜来客".to_string(),
        chapter_index: 5,
        word_count: content.chars().count() as i64,
        chapter_content: content.clone(),
        brief: preview.brief,
        style: preview.style,
    };
    let messages = build_generation_messages(&context, "", &[], false, "");
    assert_eq!(messages.len(), 2);
    let system = &messages[0].content;
    assert!(system.contains("[角色与纪律]"));
    let user = &messages[1].content;
    // 本例未钉选基石事实，基石层不渲染；其余各节按计划顺序排列。
    let order = ["【作品】", "【本章相关事实】", "【本章计划】", "【正文最近内容】", "【任务】"]
        .iter()
        .map(|header| user.find(header).unwrap_or_else(|| panic!("缺少 {header}")))
        .collect::<Vec<_>>();
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(order, sorted, "各节应按计划顺序排列");
    assert!(user.contains("沈砚佩一柄青铜短剑"));
    assert!(user.contains("查清钥匙下落"));
    assert!(user.contains("推进主线"));
    assert!(user.contains(&content[..TAIL_CHARS.min(content.len())]));
}
