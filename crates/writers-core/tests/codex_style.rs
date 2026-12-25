//! 06 阶段文风资产验收：样章校验、单段启用、文风段渲染、预算压缩与出场人物过滤。

use writers_core::agent::{build_generation_messages, ChapterContext};
use writers_core::codex::budget::BUDGET_STYLE;
use writers_core::codex::{render_style_body, style_tokens, StyleParts};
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
        .create_chapter(&book.id, Some("雪夜来客".to_string()))
        .expect("建章");
    (ctx, book.id, chapter.id)
}

fn entity(ctx: &AppContext, book_id: &str, name: &str, alias: Option<&str>) -> String {
    let id = ctx
        .save_codex_entity(
            book_id,
            CodexEntityInput {
                id: None,
                category: "character".to_string(),
                name: name.to_string(),
                aliases: Vec::new(),
                summary: Some(format!("{name}的一句话简介")),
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
    if let Some(alias) = alias {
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

fn save_sample(ctx: &AppContext, book_id: &str, text: &str, active: bool) -> Result<CodexStyleSampleDto, writers_core::shared::error::AppError> {
    ctx.save_codex_style_sample(
        book_id,
        CodexStyleSampleInput {
            id: None,
            text: text.to_string(),
            source_chapter_id: None,
            active,
        },
    )
}

fn profile(
    banned_words: Vec<&str>,
    must_keep: Vec<&str>,
    character_voice: Vec<CodexCharacterVoice>,
) -> CodexStyleProfileInput {
    CodexStyleProfileInput {
        banned_words: Some(banned_words.into_iter().map(str::to_string).collect()),
        must_keep: Some(must_keep.into_iter().map(str::to_string).collect()),
        character_voice: Some(character_voice),
    }
}

// ---------- 样章校验 ----------

#[test]
fn sample_over_300_chars_is_rejected() {
    let (ctx, book_id, _) = fixture();
    let text_301: String = "夜".repeat(301);
    assert!(save_sample(&ctx, &book_id, &text_301, false).is_err());

    let text_280: String = "雪落无声，他推门进来。".repeat(280 / 11);
    let saved = save_sample(&ctx, &book_id, &text_280, true).expect("280 字可保存");
    assert!(saved.active);
}

#[test]
fn second_active_sample_is_rejected() {
    let (ctx, book_id, _) = fixture();
    save_sample(&ctx, &book_id, "第一段样章。", true).expect("首段启用");
    let second = save_sample(&ctx, &book_id, "第二段样章。", true);
    assert!(second.is_err(), "启用第 2 段样章应返回校验错误");

    // 停用的新样章可以保存，原启用段保持唯一。
    let idle = save_sample(&ctx, &book_id, "备选样章。", false).expect("停用段可保存");
    assert!(!idle.active);
    let actives: Vec<_> = ctx
        .codex_style_samples(&book_id)
        .expect("列样章")
        .into_iter()
        .filter(|sample| sample.active)
        .collect();
    assert_eq!(actives.len(), 1);
}

// ---------- 文风段渲染 ----------

#[test]
fn enabled_sample_is_injected_into_system_prompt() {
    let (ctx, book_id, chapter_id) = fixture();
    let sample_text = "他数过，从巷口到门前一共四十七步，\
        每一步都踩在青苔上，像踩在别人的名字上。风从北边来，\
        带着河腥气，他把手拢进袖子，忽然想起很多年前，\
        也是这样的雪夜，有人在这扇门里等他，等到灯油燃尽。";
    save_sample(&ctx, &book_id, sample_text, true).expect("启用样章");

    let preview = ctx
        .assemble_brief(&book_id, &chapter_id, "雪夜，门开了。")
        .expect("装配简报");
    assert!(preview.style.contains(sample_text), "样章全文应注入");
    assert!(preview.style.contains("样例："));
    assert!(preview.style.contains("不得沿用"));
    assert!(preview.tokens.style > 0);
    assert!(preview.tokens.style <= BUDGET_STYLE);

    let messages = build_generation_messages(
        &ChapterContext {
            book_title: "长夜将明".to_string(),
            synopsis: None,
            chapter_title: "雪夜来客".to_string(),
            chapter_index: 1,
            word_count: 100,
            chapter_content: "雪夜，门开了。".to_string(),
            brief: preview.brief,
            style: preview.style,
        },
        GenerationAction::Continue,
        "",
        None,
        &[],
    );
    let system = &messages[0].content;
    assert!(system.contains("[文风]"));
    assert!(system.contains(sample_text), "system 提示包含样章全文");
    assert!(system.contains("不得沿用"));
}

#[test]
fn character_voice_only_lists_present_cast() {
    let (ctx, book_id, chapter_id) = fixture();
    let zhang = entity(&ctx, &book_id, "张三", None);
    let li = entity(&ctx, &book_id, "李四", None);
    ctx.save_codex_style_profile(
        &book_id,
        profile(
            vec!["忽然"],
            vec!["师尊"],
            vec![
                CodexCharacterVoice {
                    entity_id: Some(zhang),
                    style: "说话简短".to_string(),
                    catchphrase: "行吧".to_string(),
                },
                CodexCharacterVoice {
                    entity_id: Some(li),
                    style: "说话拖沓".to_string(),
                    catchphrase: "这个嘛".to_string(),
                },
            ],
        ),
    )
    .expect("存文风档案");

    // 本章只有张三出场（正文尾部命中名字）。
    let preview = ctx
        .assemble_brief(&book_id, &chapter_id, "张三推门进来。")
        .expect("装配简报");
    assert!(preview.style.contains("禁用词：忽然"));
    assert!(preview.style.contains("必须保持的写法：师尊"));
    assert!(preview.style.contains("张三——说话简短"));
    assert!(preview.style.contains("行吧"));
    assert!(!preview.style.contains("李四"), "未出场人物的口吻不注入");
    assert!(!preview.style.contains("语感要点"));
    assert!(!preview.style.contains("场景"));
}

#[test]
fn over_budget_drops_sample_then_voices_keeps_banned_and_must_keep() {
    let long_voice = "说话风格".repeat(300); // 900 字，约 560+ token/条
    let parts = StyleParts {
        banned_words: vec!["忽然".to_string()],
        must_keep: vec!["师尊".to_string()],
        character_voice: vec![
            CodexCharacterVoice {
                entity_id: Some("zhang".to_string()),
                style: long_voice.clone(),
                catchphrase: String::new(),
            },
            CodexCharacterVoice {
                entity_id: Some("li".to_string()),
                style: long_voice,
                catchphrase: String::new(),
            },
        ],
    };
    let cast = vec!["zhang".to_string(), "li".to_string()];
    let name_of = |id: &str| -> Option<String> {
        match id {
            "zhang" => Some("张三".to_string()),
            "li" => Some("李四".to_string()),
            _ => None,
        }
    };
    let sample = "样例文本。".repeat(30);

    // 样章 + 两条口吻超预算：先去样章，再去人物口吻；禁用词与必守写法保留。
    let body = render_style_body(&parts, Some(&sample), &cast, name_of);
    assert!(!body.contains("样例："), "超预算先去样章");
    assert!(!body.contains("张三——"), "仍超预算再去人物口吻");
    assert!(body.contains("禁用词：忽然"), "禁用词不压缩");
    assert!(body.contains("必须保持的写法：师尊"), "必守写法不压缩");
    assert!(style_tokens(&body) <= BUDGET_STYLE);

    // 只有一条口吻 + 样章在预算内：全部保留。
    let small = StyleParts {
        character_voice: parts.character_voice[..1].to_vec(),
        ..parts.clone()
    };
    let body = render_style_body(&small, Some(&sample), &["zhang".to_string()], name_of);
    assert!(body.contains("样例："));
    assert!(body.contains("张三——"));
    assert!(style_tokens(&body) <= BUDGET_STYLE);
}

#[test]
fn empty_style_profile_renders_nothing() {
    let (ctx, book_id, chapter_id) = fixture();
    let preview = ctx
        .assemble_brief(&book_id, &chapter_id, "雪夜。")
        .expect("装配简报");
    assert!(preview.style.is_empty());
    assert_eq!(preview.tokens.style, 0);

    let system = writers_core::codex::render_system(Some(&preview.style));
    assert!(!system.contains("[文风]"), "文风为空时不渲染文风段");
}

#[test]
fn react_system_appends_style_after_guidance() {
    let system = "你是中文小说写作助手，专注正文产出。";
    let styled = writers_core::codex::append_style(system, "禁用词：忽然");
    assert!(styled.starts_with(system));
    assert!(styled.contains("\n\n[文风]\n禁用词：忽然"));

    assert_eq!(
        writers_core::codex::append_style(system, "  "),
        system,
        "空文风不追加"
    );
}
