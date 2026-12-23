//! 第一版骨架的核心行为测试：迁移、WAL、持久化、配置 CRUD、Agent 两种模式。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use writers_core::agent::{AgentService, AgentTask, AgentTool};
use writers_core::commands::AppContext;
use writers_core::llm::secrets::{MemorySecretStore, SecretStore};
use writers_core::llm::{ChatRequest, ChatResponse, ModelGateway};
use writers_core::shared::dto::{
    AgentMode, AgentRequest, BookInput, ChapterUpdate, ModelInput, ProviderInput,
};
use writers_core::shared::error::AppError;
use writers_core::store::Store;

fn ctx_in_memory() -> (AppContext, Arc<MemorySecretStore>) {
    let secrets = Arc::new(MemorySecretStore::default());
    let ctx = AppContext::from_parts(
        Store::open_in_memory().expect("内存库初始化"),
        secrets.clone(),
        std::env::temp_dir(),
    );
    (ctx, secrets)
}

#[test]
fn migration_creates_tables_and_enables_wal() {
    let dir = tempfile::tempdir().expect("临时目录");
    let ctx = AppContext::new(dir.path()).expect("初始化 AppContext");

    let (tables, usage_table, version, journal) = ctx
        .store()
        .with_conn(|conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'
                   AND name IN ('provider', 'model', 'book', 'chapter')",
                [],
                |row| row.get(0),
            )?;
            let usage: i64 = conn.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'usage_log'",
                [],
                |row| row.get(0),
            )?;
            let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
            let journal: String = conn.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
            Ok((count, usage, version, journal))
        })
        .expect("查询库结构");

    assert_eq!(tables, 4, "四张基础表应全部创建");
    assert_eq!(usage_table, 1, "0002 迁移应创建 usage_log");
    assert_eq!(version, 4, "迁移版本应为 4");
    assert_eq!(journal.to_lowercase(), "wal", "磁盘库应开启 WAL");
    assert!(dir.path().join("writers.db").exists());
}

#[test]
fn book_survives_restart_and_chapters_cascade() {
    let dir = tempfile::tempdir().expect("临时目录");
    let book_id = {
        let ctx = AppContext::new(dir.path()).expect("首次启动");
        let book = ctx
            .create_book(BookInput {
                id: None,
                title: "  长夜将尽  ".to_string(),
                subtitle: Some("第一部".to_string()),
                synopsis: None,
            })
            .expect("新建书籍");
        assert_eq!(book.title, "长夜将尽", "书名应 trim");
        assert_eq!(book.chapter_count, 1, "新建书自带第 1 章");
        assert_eq!(
            ctx.chapters(&book.id).expect("章节列表").len(),
            1,
            "应自动创建一章"
        );

        // 再加一章，验证外键级联。
        let chapter = ctx
            .create_chapter(&book.id, Some("第一章".to_string()))
            .expect("新建章节");
        assert_eq!(chapter.order_index, 1);
        book.id
    };

    // 重启：同一数据目录重新打开。
    let ctx = AppContext::new(dir.path()).expect("二次启动");
    let books = ctx.books().expect("读取书架");
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].id, book_id);
    assert_eq!(books[0].chapter_count, 2);
    assert_eq!(ctx.chapters(&book_id).expect("章节列表").len(), 2);

    ctx.delete_book(&book_id).expect("删除书籍");
    let remaining: i64 = ctx
        .store()
        .with_conn(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM chapter", [], |row| row.get(0))?))
        .expect("统计章节");
    assert_eq!(remaining, 0, "删书应级联删除章节");
}

#[test]
fn chapter_create_edit_status_and_persist() {
    let dir = tempfile::tempdir().expect("临时目录");
    let book_id;
    let chapter_id;

    {
        let ctx = AppContext::new(dir.path()).expect("首次启动");
        let book = ctx
            .create_book(BookInput {
                id: None,
                title: "长夜将尽".to_string(),
                subtitle: None,
                synopsis: None,
            })
            .expect("新建书籍");
        book_id = book.id.clone();

        let first = ctx.chapters(&book_id).expect("章节列表").remove(0);
        assert_eq!(first.title, "未命名");
        assert_eq!(first.content, "");
        chapter_id = first.id.clone();

        let updated = ctx
            .update_chapter(
                &chapter_id,
                ChapterUpdate {
                    title: Some("雪夜来客".to_string()),
                    content: Some("雪落下来的时候，\n\n他把钥匙按进掌心。".to_string()),
                    status: Some("revise".to_string()),
                },
            )
            .expect("更新章节");
        assert_eq!(updated.title, "雪夜来客");
        assert_eq!(updated.status, "revise");
        // 去掉空白后的字符数。
        assert_eq!(updated.word_count, 17);

        let second = ctx
            .create_chapter(&book_id, Some("第二章".to_string()))
            .expect("新建章节");
        assert_eq!(second.order_index, 1);

        let bad_status = ctx.update_chapter(
            &chapter_id,
            ChapterUpdate {
                status: Some("done".to_string()),
                ..ChapterUpdate::default()
            },
        );
        assert!(matches!(bad_status, Err(AppError::Validation(_))));
        assert!(ctx
            .update_chapter(
                "missing",
                ChapterUpdate {
                    content: Some("x".to_string()),
                    ..ChapterUpdate::default()
                }
            )
            .is_err());
    }

    // 重启后正文、字数、状态都还在。
    let ctx = AppContext::new(dir.path()).expect("二次启动");
    let chapters = ctx.chapters(&book_id).expect("章节列表");
    assert_eq!(chapters.len(), 2);
    let saved = chapters.iter().find(|c| c.id == chapter_id).expect("章节仍在");
    assert_eq!(saved.title, "雪夜来客");
    assert_eq!(saved.status, "revise");
    assert_eq!(saved.word_count, 17);
    assert!(saved.content.contains("钥匙"));
    assert_eq!(ctx.books().expect("书架")[0].chapter_count, 2);
}

#[test]
fn chapter_create_requires_existing_book() {
    let (ctx, _) = ctx_in_memory();
    let err = ctx.create_chapter("no-such-book", None).unwrap_err();
    assert!(matches!(err, AppError::NotFound(_)));
}

#[test]
fn provider_and_model_crud_keeps_secret_out_of_db() {
    let (ctx, secrets) = ctx_in_memory();

    let provider = ctx
        .save_provider(ProviderInput {
            id: None,
            name: "DeepSeek".to_string(),
            kind: "openai-compatible".to_string(),
            base_url: "https://api.deepseek.com/v1/".to_string(),
            api_key: Some("sk-test".to_string()),
        })
        .expect("保存供应商");
    assert_eq!(
        provider.base_url, "https://api.deepseek.com/v1",
        "应去掉尾部斜杠"
    );
    assert!(provider.has_api_key);
    assert_eq!(
        secrets.get(&provider.id).expect("读取内存密钥").as_deref(),
        Some("sk-test")
    );

    // 数据库里不应出现明文 Key。
    let dump: String = ctx
        .store()
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT COALESCE(api_key_ref, '') FROM provider WHERE id = ?1",
                [&provider.id],
                |row| row.get(0),
            )?)
        })
        .expect("读取引用");
    assert!(dump.starts_with("db://secret/"));
    assert!(!dump.contains("sk-test"));

    let first = ctx
        .save_model(ModelInput {
            id: None,
            provider_id: provider.id.clone(),
            name: "deepseek-chat".to_string(),
            display_name: "DeepSeek Chat".to_string(),
            context_window: 64_000,
            temperature: 0.8,
            is_default: true,
        })
        .expect("保存模型");
    let second = ctx
        .save_model(ModelInput {
            id: None,
            provider_id: provider.id.clone(),
            name: "deepseek-reasoner".to_string(),
            display_name: String::new(),
            context_window: 128_000,
            temperature: 0.6,
            is_default: true,
        })
        .expect("保存第二个模型");
    assert_eq!(
        second.display_name, "deepseek-reasoner",
        "displayName 缺省取标识"
    );

    let groups = ctx.providers_with_models().expect("读取配置");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].models.len(), 2);
    let defaults = groups[0].models.iter().filter(|m| m.is_default).count();
    assert_eq!(defaults, 1, "同供应商只允许一个默认模型");
    assert!(
        !groups[0]
            .models
            .iter()
            .find(|m| m.id == first.id)
            .unwrap()
            .is_default
    );

    ctx.delete_provider(&provider.id).expect("删除供应商");
    assert!(
        secrets.get(&provider.id).expect("读取密钥").is_none(),
        "Key 应一并清理"
    );
    let models_left: i64 = ctx
        .store()
        .with_conn(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM model", [], |row| row.get(0))?))
        .expect("统计模型");
    assert_eq!(models_left, 0, "删除供应商应级联删除模型");
}

#[test]
fn validation_rejects_bad_input() {
    let (ctx, _) = ctx_in_memory();

    let empty_title = ctx.create_book(BookInput {
        id: None,
        title: "   ".to_string(),
        subtitle: None,
        synopsis: None,
    });
    assert!(matches!(empty_title, Err(AppError::Validation(_))));

    let bad_url = ctx.save_provider(ProviderInput {
        id: None,
        name: "x".to_string(),
        kind: "openai-compatible".to_string(),
        base_url: "api.example.com".to_string(),
        api_key: None,
    });
    assert!(matches!(bad_url, Err(AppError::Validation(_))));

    let provider = ctx
        .save_provider(ProviderInput {
            id: None,
            name: "本地".to_string(),
            kind: "openai-compatible".to_string(),
            base_url: "http://localhost:11434/v1".to_string(),
            api_key: None,
        })
        .expect("本地网关允许无 Key");
    assert!(!provider.has_api_key);

    let bad_temp = ctx.save_model(ModelInput {
        id: None,
        provider_id: provider.id,
        name: "m".to_string(),
        display_name: String::new(),
        context_window: 8_000,
        temperature: 3.0,
        is_default: false,
    });
    assert!(matches!(bad_temp, Err(AppError::Validation(_))));
}

#[derive(Clone)]
struct MockGateway {
    responses: Arc<Mutex<VecDeque<String>>>,
    calls: Arc<Mutex<Vec<ChatRequest>>>,
}

impl MockGateway {
    fn new(responses: Vec<&str>) -> Self {
        Self {
            responses: Arc::new(Mutex::new(
                responses.into_iter().map(str::to_string).collect(),
            )),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn call_count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}

impl ModelGateway for MockGateway {
    fn chat(&self, request: ChatRequest) -> writers_core::AppResult<ChatResponse> {
        self.calls.lock().unwrap().push(request);
        // 约定：形如 `tool:<id>|<name>|<arguments-json>` 的响应表示
        // 原生工具调用轮；其余按纯文本正文处理。
        let content = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| "{}".to_string());
        let mut tool_calls = Vec::new();
        let mut text = content.as_str();
        if let Some(rest) = text.strip_prefix("tool:") {
            let mut parts = rest.splitn(3, '|');
            let id = parts.next().unwrap_or_default().to_string();
            let name = parts.next().unwrap_or_default().to_string();
            let arguments = parts
                .next()
                .and_then(|json| serde_json::from_str(json).ok())
                .unwrap_or(serde_json::Value::Null);
            tool_calls.push(writers_core::llm::ToolCallOut {
                id,
                name,
                arguments,
            });
            text = "";
        }
        Ok(ChatResponse {
            content: text.to_string(),
            tool_calls,
            prompt_tokens: Some(1),
            completion_tokens: Some(1),
        })
    }

    fn list_models(
        &self,
    ) -> writers_core::AppResult<Vec<writers_core::shared::dto::RemoteModelDto>> {
        Ok(vec![])
    }
}

struct EchoTool;

impl AgentTool for EchoTool {
    fn name(&self) -> &str {
        "echo"
    }

    fn description(&self) -> &str {
        "原样返回输入"
    }

    fn call(&self, input: &str) -> writers_core::AppResult<String> {
        Ok(input.to_string())
    }
}

fn task(mode: AgentMode) -> AgentTask {
    AgentTask {
        model: "mock".to_string(),
        temperature: 0.7,
        context_window: 8_000,
        system: None,
        prompt: "写一句开头".to_string(),
        history: Vec::new(),
        mode,
    }
}

#[test]
fn direct_mode_makes_exactly_one_call() {
    let gateway = MockGateway::new(vec!["夜色像墨一样压下来。"]);
    let service = AgentService::new(gateway.clone());
    let outcome = service.run(task(AgentMode::Direct)).expect("direct 生成");
    assert_eq!(outcome.steps, 1);
    assert_eq!(outcome.mode, AgentMode::Direct);
    assert_eq!(outcome.content, "夜色像墨一样压下来。");
    assert_eq!(gateway.call_count(), 1, "direct 模式只应调用一次模型");
}

#[test]
fn react_mode_executes_tool_then_finishes() {
    let gateway = MockGateway::new(vec![
        "tool:call-1|echo|\"设定：雨夜\"",
        "雨夜里，他推开了门。",
    ]);
    let calls = Arc::new(Mutex::new(0usize));
    struct CountingTool(Arc<Mutex<usize>>);
    impl AgentTool for CountingTool {
        fn name(&self) -> &str {
            "echo"
        }
        fn description(&self) -> &str {
            "计数"
        }
        fn call(&self, _input: &str) -> writers_core::AppResult<String> {
            *self.0.lock().unwrap() += 1;
            Ok("ok".to_string())
        }
    }
    let service = AgentService::new(gateway)
        .with_tools(vec![Box::new(CountingTool(calls.clone()))])
        .with_max_steps(3);
    let outcome = service.run(task(AgentMode::React)).expect("react 生成");
    assert_eq!(outcome.steps, 2);
    assert_eq!(outcome.content, "雨夜里，他推开了门。");
    assert_eq!(*calls.lock().unwrap(), 1, "工具应被调用一次");
}

#[test]
fn react_mode_requires_tools_and_respects_max_steps() {
    let gateway = MockGateway::new(vec!["tool:1|echo|\"a\""]);
    let service = AgentService::new(gateway).with_max_steps(2);
    let err = service.run(task(AgentMode::React)).unwrap_err();
    assert!(matches!(err, AppError::Validation(_)));

    let gateway = MockGateway::new(vec![
        "tool:1|echo|\"a\"",
        "tool:2|echo|\"b\"",
        "tool:3|echo|\"c\"",
    ]);
    let service = AgentService::new(gateway)
        .with_tools(vec![Box::new(EchoTool)])
        .with_max_steps(2);
    let outcome = service.run(task(AgentMode::React)).expect("步数用尽仍返回");
    assert_eq!(outcome.steps, 2);
}

#[test]
fn context_trimming_keeps_system_and_latest() {
    use writers_core::llm::{fit_context, ChatMessage};
    let long = "字".repeat(4_000);
    let messages = vec![
        ChatMessage::system("系统"),
        ChatMessage::user(&long),
        ChatMessage::assistant(&long),
        ChatMessage::user("最新问题"),
    ];
    let fitted = fit_context(messages, 2_000);
    assert!(matches!(
        fitted.first().unwrap().role,
        writers_core::llm::Role::System
    ));
    assert_eq!(fitted.last().unwrap().content, "最新问题");
    assert!(fitted.len() < 4);
}

#[test]
fn generate_requires_configured_model() {
    let (ctx, _) = ctx_in_memory();
    let err = ctx
        .generate(AgentRequest {
            provider_id: None,
            model_id: None,
            prompt: "写点东西".to_string(),
            system: None,
            mode: AgentMode::Direct,
        })
        .unwrap_err();
    assert!(matches!(err, AppError::MissingModel(_)));
}
