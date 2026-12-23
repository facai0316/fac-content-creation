//! 生成链路中不依赖网络的边界：模型/Key 缺失提示、空消息校验、用量落库。

use std::sync::Arc;

use writers_core::commands::AppContext;
use writers_core::llm::secrets::{MemorySecretStore, SecretStore};
use writers_core::shared::dto::{
    BookInput, GenerationAction, GenerationRequest, ModelInput, ProviderInput,
};
use writers_core::store::{usage, Store};

fn ctx_in_memory() -> (AppContext, Arc<MemorySecretStore>) {
    let secrets = Arc::new(MemorySecretStore::default());
    let ctx = AppContext::from_parts(
        Store::open_in_memory().expect("内存库初始化"),
        secrets.clone(),
        std::env::temp_dir(),
    );
    (ctx, secrets)
}

fn seed_book(ctx: &AppContext) -> (String, String) {
    let book = ctx
        .create_book(BookInput {
            id: None,
            title: "长夜将明".to_string(),
            subtitle: None,
            synopsis: Some("民国背景。".to_string()),
        })
        .expect("建书");
    let chapter = ctx.chapters(&book.id).expect("章节").remove(0);
    (book.id, chapter.id)
}

fn request(book_id: &str, chapter_id: &str, prompt: &str) -> GenerationRequest {
    GenerationRequest {
        model_id: None,
        book_id: book_id.to_string(),
        chapter_id: chapter_id.to_string(),
        action: GenerationAction::Chat,
        mode: writers_core::shared::dto::AgentMode::Direct,
        prompt: prompt.to_string(),
        selection: None,
        chapter_content: None,
        history: Vec::new(),
    }
}

#[test]
fn missing_model_is_reported_before_network() {
    let (ctx, _) = ctx_in_memory();
    let (book_id, chapter_id) = seed_book(&ctx);
    let mut sink = |_: &str| {};
    let mut step_sink = |_: writers_core::shared::events::AgentStep| {};
    let error = ctx
        .generate_stream("gen-1", &request(&book_id, &chapter_id, "你好"), &mut sink, &mut step_sink)
        .unwrap_err();
    assert_eq!(error.code(), "missing_model");
    assert!(error.to_string().contains("设置页"));
}

#[test]
fn missing_secret_maps_to_invalid_key() {
    let (ctx, secrets) = ctx_in_memory();
    let (book_id, chapter_id) = seed_book(&ctx);
    let provider = ctx
        .save_provider(ProviderInput {
            id: None,
            name: "DeepSeek".to_string(),
            kind: "openai-compatible".to_string(),
            base_url: "https://api.deepseek.com/v1".to_string(),
            api_key: Some("sk-test".to_string()),
        })
        .expect("建供应商");
    ctx.save_model(ModelInput {
        id: None,
        provider_id: provider.id.clone(),
        name: "deepseek-chat".to_string(),
        display_name: "DeepSeek Chat".to_string(),
        context_window: 32_000,
        temperature: 0.7,
        is_default: true,
    })
    .expect("建模型");
    // 模拟钥匙串条目丢失/未授权。
    secrets.delete(&provider.id).expect("删除密钥");

    let mut sink = |_: &str| {};
    let mut step_sink = |_: writers_core::shared::events::AgentStep| {};
    let error = ctx
        .generate_stream("gen-2", &request(&book_id, &chapter_id, "你好"), &mut sink, &mut step_sink)
        .unwrap_err();
    assert_eq!(error.code(), "invalid_key");
}

#[test]
fn empty_chat_prompt_is_rejected() {
    let (ctx, _) = ctx_in_memory();
    let (book_id, chapter_id) = seed_book(&ctx);
    let mut sink = |_: &str| {};
    let mut step_sink = |_: writers_core::shared::events::AgentStep| {};
    let error = ctx
        .generate_stream("gen-3", &request(&book_id, &chapter_id, "   "), &mut sink, &mut step_sink)
        .unwrap_err();
    assert_eq!(error.code(), "validation");
}

#[test]
fn usage_rows_are_listed_newest_first() {
    let (ctx, _) = ctx_in_memory();
    let make = |id: &str, created_at: &str| usage::UsageRecord {
        id: id.to_string(),
        provider_id: Some("p".to_string()),
        model_id: Some("m".to_string()),
        model_name: "deepseek-chat".to_string(),
        book_id: Some("b".to_string()),
        chapter_id: Some("c".to_string()),
        action: "continue".to_string(),
        status: "ok".to_string(),
        prompt_tokens: 100,
        completion_tokens: 40,
        total_tokens: 140,
        created_at: created_at.to_string(),
    };

    ctx.store()
        .with_conn(|conn| {
            usage::insert(conn, &make("u1", "2026-12-21T10:00:00+08:00"))?;
            usage::insert(conn, &make("u2", "2026-12-21T11:30:00+08:00"))
        })
        .expect("写入用量");

    let rows = ctx.recent_usage(10).expect("读取用量");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, "u2");
    assert_eq!(rows[0].total_tokens, 140);
    assert_eq!(rows[1].action, "continue");
    assert_eq!(rows[0].status, "ok");
}
