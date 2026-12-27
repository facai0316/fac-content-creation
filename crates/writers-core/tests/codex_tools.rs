//! 04 阶段检索工具验收：按当前章取值、完整文本返回、别名命中、
//! chapter 上限校验、知情门控与剧情线/时间线查询。

use writers_core::agent::AgentTool;
use writers_core::commands::codex::codex_read_tools;
use writers_core::commands::AppContext;
use writers_core::shared::dto::*;
use writers_core::shared::error::AppError;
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
            synopsis: None,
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
                bio: Some(format!("{name}的小传")).into(),
                image_ref: None,
                prototype: None,
                faction_id: None,
                locked_fields: None,
                last_chapter: None,
            },
        )
        .expect("建实体")
        .id;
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
    entity_id: &str,
    text: &str,
    from_chapter_id: Option<&str>,
) -> CodexFactDto {
    ctx.save_codex_fact(
        book_id,
        CodexFactInput {
            id: None,
            entity_id: Some(entity_id.to_string()),
            text: text.to_string(),
            facet: "identity".to_string(),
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

fn read_tool<'a>(tools: &'a [Box<dyn AgentTool>], name: &str) -> &'a dyn AgentTool {
    tools
        .iter()
        .find(|tool| tool.name() == name)
        .unwrap_or_else(|| panic!("工具 {name} 应已注册"))
        .as_ref()
}

#[test]
fn get_entity_respects_chapter_timepoint() {
    let (ctx, book_id, chapters) = fixture();
    let shen = entity(&ctx, &book_id, "沈砚", vec!["老沈"]);
    let always = fact(&ctx, &book_id, &shen, "沈砚追查一枚青铜钥匙", None);
    let later = fact(&ctx, &book_id, &shen, "沈砚已加入听风楼", Some(&chapters[7]));
    let tools = codex_read_tools(ctx.store(), 8);

    // 第 5 章时点：第 8 章才生效的事实不可见。
    let output = read_tool(&tools, "get_entity").call(&format!(
        r#"{{"book_id":"{book_id}","name":"沈砚","chapter":5}}"#
    ))
    .expect("取实体");
    assert!(output.contains(&always.text));
    assert!(!output.contains(&later.text), "第 8 章才生效的事实不应出现在第 5 章");

    // 缺省取当前章（第 8 章）：两者都可见。
    let output = read_tool(&tools, "get_entity")
        .call(&format!(r#"{{"book_id":"{book_id}","name":"沈砚"}}"#))
        .expect("取实体");
    assert!(output.contains(&always.text) && output.contains(&later.text));

    // 传入大于当前章的 chapter 返回校验错误。
    let tools = codex_read_tools(ctx.store(), 5);
    let error = read_tool(&tools, "get_entity")
        .call(&format!(
            r#"{{"book_id":"{book_id}","name":"沈砚","chapter":6}}"#
        ))
        .unwrap_err();
    assert!(matches!(error, AppError::Validation(_)));
    assert!(error.to_string().contains("不能大于当前章"));
}

#[test]
fn get_entity_resolves_alias_and_bio() {
    let (ctx, book_id, _) = fixture();
    entity(&ctx, &book_id, "陈默", vec!["老陈"]);
    let tools = codex_read_tools(ctx.store(), 1);
    let output = read_tool(&tools, "get_entity")
        .call(&format!(r#"{{"book_id":"{book_id}","name":"老陈"}}"#))
        .expect("按别名取实体");
    assert!(output.contains("陈默"));
    assert!(output.contains("一句话简介"));
    assert!(output.contains("陈默的小传"), "小传应包含在整包里");
}

#[test]
fn search_facts_returns_full_text_and_hits_alias() {
    let (ctx, book_id, _) = fixture();
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    let chen = entity(&ctx, &book_id, "陈默", vec!["老陈"]);
    // 一条 79 字的长事实。
    let mut long = String::new();
    while long.chars().count() < 79 {
        long.push_str("沈砚沿着旧城墙走了一整夜，数清了所有垛口。");
    }
    let long: String = long.chars().take(79).collect();
    let chen_fact = fact(&ctx, &book_id, &chen, "陈默随身带着一把旧刀", None);
    fact(&ctx, &book_id, &shen, &long, None);

    let tools = codex_read_tools(ctx.store(), 1);

    // 79 字事实完整返回，不截断。
    let output = read_tool(&tools, "search_facts")
        .call(&format!(r#"{{"book_id":"{book_id}","query":"沈砚"}}"#))
        .expect("搜索事实");
    assert!(output.contains(&long), "事实全文应完整返回");

    // 两字人名查询：不返回只在正文里含该字串、与本人无关的事实。
    let output = read_tool(&tools, "search_facts")
        .call(&format!(r#"{{"book_id":"{book_id}","query":"陈默"}}"#))
        .expect("搜索事实");
    assert!(output.contains("陈默随身带着一把旧刀"));
    assert!(!output.contains(&long), "沈砚的事实不应因文本含「陈默」而命中");

    // 别名查询命中本人。
    let output = read_tool(&tools, "search_facts")
        .call(&format!(r#"{{"book_id":"{book_id}","query":"老陈"}}"#))
        .expect("别名搜索");
    assert!(output.contains(&chen_fact.text));

    // 关键词不足 2 字直接拒绝。
    let error = read_tool(&tools, "search_facts")
        .call(&format!(r#"{{"book_id":"{book_id}","query":"陈"}}"#))
        .unwrap_err();
    assert!(matches!(error, AppError::Validation(_)));
}

#[test]
fn search_facts_caps_results_with_note() {
    let (ctx, book_id, _) = fixture();
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    for index in 0..14 {
        fact(
            &ctx,
            &book_id,
            &shen,
            &format!("沈砚的第{index}条长事实：他沿着旧城墙走了整整一夜，数清了垛口"),
            None,
        );
    }
    let tools = codex_read_tools(ctx.store(), 1);
    let output = read_tool(&tools, "search_facts")
        .call(&format!(r#"{{"book_id":"{book_id}","query":"沈砚"}}"#))
        .expect("搜索事实");
    assert!(output.contains("还有更多结果"), "超预算应附提示");
    let value: serde_json::Value = serde_json::from_str(&output).expect("输出 JSON");
    let groups = value["entities"].as_array().expect("分组");
    let total: usize = groups
        .iter()
        .map(|group| group["facts"].as_array().map(Vec::len).unwrap_or(0))
        .sum();
    assert!(total < 14, "超出预算应减少条数");
}

#[test]
fn thread_tools_list_and_detail() {
    let (ctx, book_id, chapters) = fixture();
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    let chen = entity(&ctx, &book_id, "陈默", vec![]);
    let thread = ctx
        .save_codex_thread(
            &book_id,
            CodexThreadInput {
                id: None,
                kind: "foreshadow".to_string(),
                title: "青铜钥匙的来历".to_string(),
                summary: Some("第 2 章埋下，第 6 章到期".to_string()).into(),
                parties: Some(vec![shen.clone(), chen.clone()]),
                planted_chapter_id: Some(chapters[1].clone()),
                due_chapter_id: Some(chapters[5].clone()),
                status: "open".to_string(),
                last_beat_chapter_id: None,
                delivered_chapter_id: None,
                beats: Some(vec![CodexThreadBeat {
                    chapter_id: Some(chapters[1].clone()),
                    note: "沈砚在当铺看见同一枚钥匙".to_string(),
                }]),
            },
        )
        .expect("建剧情线");
    let tools = codex_read_tools(ctx.store(), 1);

    let output = read_tool(&tools, "list_threads")
        .call(&format!(r#"{{"book_id":"{book_id}"}}"#))
        .expect("列剧情线");
    assert!(output.contains("青铜钥匙的来历"));
    assert!(output.contains(&thread.id));

    let output = read_tool(&tools, "get_thread")
        .call(&format!(
            r#"{{"book_id":"{book_id}","thread_id":"{}"}}"#,
            thread.id
        ))
        .expect("剧情线详情");
    assert!(output.contains("沈砚在当铺看见同一枚钥匙"), "推进记录应完整返回");
    assert!(output.contains("青铜钥匙的来历"));

    // 状态过滤与非法状态校验。
    let output = read_tool(&tools, "list_threads")
        .call(&format!(r#"{{"book_id":"{book_id}","status":"paid_off"}}"#))
        .expect("按状态过滤");
    assert!(!output.contains("青铜钥匙的来历"), "open 线不应出现在 closed 里");
    let error = read_tool(&tools, "list_threads")
        .call(&format!(r#"{{"book_id":"{book_id}","status":"nope"}}"#))
        .unwrap_err();
    assert!(matches!(error, AppError::Validation(_)));
}

#[test]
fn timeline_covers_range_per_chapter() {
    let (ctx, book_id, chapters) = fixture();
    ctx.save_codex_timeline(
        &book_id,
        CodexTimelineInput {
            chapter_id: Some(chapters[1].clone()),
            chapter_no: None,
            story_time: Some("第二日清晨".to_string()).into(),
            events: Some(r#"[{"title":"沈砚出门","kind":"custom"}]"#.to_string()).into(),
            outcome: Some("钥匙到手".to_string()).into(),
        },
    )
    .expect("存时间线");
    let tools = codex_read_tools(ctx.store(), 1);
    let output = read_tool(&tools, "get_timeline")
        .call(&format!(
            r#"{{"book_id":"{book_id}","fromChapter":1,"toChapter":4}}"#
        ))
        .expect("查时间线");
    let value: serde_json::Value = serde_json::from_str(&output).expect("输出 JSON");
    let rows = value["chapters"].as_array().expect("章节列表");
    assert_eq!(rows.len(), 4, "区间内每章一行");
    assert_eq!(rows[0]["storyTime"], serde_json::Value::Null);
    assert_eq!(rows[1]["storyTime"], serde_json::json!("第二日清晨"));
    assert_eq!(
        rows[1]["events"][0]["title"],
        serde_json::json!("沈砚出门"),
        "事件应为解析后的数组"
    );
    assert_eq!(rows[1]["outcome"], serde_json::json!("钥匙到手"));

    let error = read_tool(&tools, "get_timeline")
        .call(&format!(
            r#"{{"book_id":"{book_id}","fromChapter":5,"toChapter":2}}"#
        ))
        .unwrap_err();
    assert!(matches!(error, AppError::Validation(_)));
}

#[test]
fn who_knows_gated_by_option() {
    let (ctx, book_id, chapters) = fixture();
    let shen = entity(&ctx, &book_id, "沈砚", vec![]);
    let chen = entity(&ctx, &book_id, "陈默", vec![]);
    let target = fact(&ctx, &book_id, &shen, "沈砚的钥匙是赝品", None);
    let tools = codex_read_tools(ctx.store(), 1);

    // 默认关闭：直接提示，不查询。
    let output = read_tool(&tools, "who_knows")
        .call(&format!(
            r#"{{"book_id":"{book_id}","target_id":"{}"}}"#,
            target.id
        ))
        .expect("知情查询");
    assert_eq!(output, "知情功能未开启");

    ctx.save_codex_options(
        &book_id,
        CodexOptionsInput {
            knowledge_enabled: true,
        },
    )
    .expect("开启知情");
    ctx.save_codex_knowledge(
        &book_id,
        CodexKnowledgeInput {
            id: None,
            knower_id: chen.clone(),
            target_type: "fact".to_string(),
            target_id: target.id.clone(),
            learned_chapter_id: Some(chapters[2].clone()),
            how: "seen".to_string(),
        },
    )
    .expect("存知情");

    // 按 target_id 查：谁知道这条事实。
    let output = read_tool(&tools, "who_knows")
        .call(&format!(
            r#"{{"book_id":"{book_id}","target_id":"{}"}}"#,
            target.id
        ))
        .expect("知情查询");
    assert!(output.contains("陈默"));
    assert!(output.contains("沈砚的钥匙是赝品"));

    // 按 entity_id 查：该角色知道什么 + 关于 TA 的记录。
    let output = read_tool(&tools, "who_knows")
        .call(&format!(
            r#"{{"book_id":"{book_id}","entity_id":"{chen}"}}"#
        ))
        .expect("按角色查知情");
    assert!(output.contains("陈默"));

    // 缺 target_id 与 entity_id 时校验失败。
    let error = read_tool(&tools, "who_knows")
        .call(&format!(r#"{{"book_id":"{book_id}"}}"#))
        .unwrap_err();
    assert!(matches!(error, AppError::Validation(_)));
}
