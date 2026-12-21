//! commands：应用层用例。Tauri 层只做参数透传与事件广播，业务规则都在这里。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::agent::{
    build_generation_messages, AgentService, AgentTask, ChapterContext,
};
use crate::llm::openai::OpenAiCompatibleGateway;
use crate::llm::secrets::{self, SecretStore};
use crate::llm::{estimate_tokens, ChatRequest, ModelGateway};
use crate::shared::dto::*;
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::{book, chapter, model, provider, usage, Store};

pub struct AppContext {
    store: Arc<Store>,
    secrets: Arc<dyn SecretStore>,
    data_dir: PathBuf,
    /// 正在进行的生成：generation_id -> 取消标记。
    cancellations: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl AppContext {
    /// 生产入口：数据库放在 Tauri 的 app_data_dir 下。
    pub fn new(data_dir: impl AsRef<Path>) -> AppResult<Self> {
        let data_dir = data_dir.as_ref().to_path_buf();
        let store = Store::open(data_dir.join("writers.db"))?;
        let secrets = secrets::default_secret_store(&data_dir);
        Ok(Self {
            store: Arc::new(store),
            secrets,
            data_dir,
            cancellations: Mutex::new(HashMap::new()),
        })
    }

    /// 测试入口：注入内存库与内存密钥。
    pub fn from_parts(store: Store, secrets: Arc<dyn SecretStore>, data_dir: PathBuf) -> Self {
        Self {
            store: Arc::new(store),
            secrets,
            data_dir,
            cancellations: Mutex::new(HashMap::new()),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn db_path(&self) -> String {
        self.store
            .path()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| ":memory:".to_string())
    }

    pub fn store(&self) -> Arc<Store> {
        Arc::clone(&self.store)
    }

    // ---------- provider / model ----------

    pub fn providers_with_models(&self) -> AppResult<Vec<ProviderWithModels>> {
        self.store.with_conn(|conn| {
            let providers = provider::list(conn)?;
            let models = model::list_all(conn)?;
            Ok(providers
                .into_iter()
                .map(|record| {
                    let provider_dto = to_provider_dto(&record);
                    let provider_models = models
                        .iter()
                        .filter(|m| m.provider_id == record.id)
                        .map(to_model_dto)
                        .collect();
                    ProviderWithModels {
                        provider: provider_dto,
                        models: provider_models,
                    }
                })
                .collect())
        })
    }

    pub fn save_provider(&self, input: ProviderInput) -> AppResult<ProviderDto> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::Validation("供应商名称不能为空".to_string()));
        }
        let base_url = input.base_url.trim().trim_end_matches('/').to_string();
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err(AppError::Validation(
                "Base URL 需以 http:// 或 https:// 开头".to_string(),
            ));
        }
        let kind = if input.kind.trim().is_empty() {
            "openai-compatible".to_string()
        } else {
            input.kind.trim().to_string()
        };

        let now = now_iso();
        let existing = match &input.id {
            Some(id) => self.store.with_conn(|conn| provider::find(conn, id))?,
            None => None,
        };

        let record = match existing {
            Some(mut record) => {
                record.name = name;
                record.kind = kind;
                record.base_url = base_url;
                record.updated_at = now;
                self.store
                    .with_conn(|conn| provider::update(conn, &record))?;
                record
            }
            None => {
                let record = provider::ProviderRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    name,
                    kind,
                    base_url,
                    api_key_ref: None,
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.store
                    .with_conn(|conn| provider::insert(conn, &record))?;
                record
            }
        };

        if let Some(key) = input
            .api_key
            .as_ref()
            .map(|k| k.trim())
            .filter(|k| !k.is_empty())
        {
            self.secrets.set(&record.id, key)?;
            let mut updated = record.clone();
            updated.api_key_ref = Some(secrets::key_ref(&record.id));
            self.store
                .with_conn(|conn| provider::update(conn, &updated))?;
            return Ok(to_provider_dto(&updated));
        }

        Ok(to_provider_dto(&record))
    }

    pub fn delete_provider(&self, id: &str) -> AppResult<()> {
        let affected = self.store.with_conn(|conn| provider::delete(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("供应商 {id}")));
        }
        // Key 已在库外，删除失败不影响主流程，避免脏配置。
        let _ = self.secrets.delete(id);
        Ok(())
    }

    pub fn save_model(&self, input: ModelInput) -> AppResult<ModelDto> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::Validation("模型标识不能为空".to_string()));
        }
        if input.context_window <= 0 {
            return Err(AppError::Validation("上下文窗口必须大于 0".to_string()));
        }
        if !(0.0..=2.0).contains(&input.temperature) {
            return Err(AppError::Validation("温度需在 0 到 2 之间".to_string()));
        }

        let now = now_iso();
        let record = match &input.id {
            Some(id) => {
                let mut record = self
                    .store
                    .with_conn(|conn| model::find(conn, id))?
                    .ok_or_else(|| AppError::NotFound(format!("模型 {id}")))?;
                record.provider_id = input.provider_id.clone();
                record.name = name;
                record.display_name = if input.display_name.trim().is_empty() {
                    record.name.clone()
                } else {
                    input.display_name.trim().to_string()
                };
                record.context_window = input.context_window;
                record.temperature = input.temperature;
                record.is_default = input.is_default;
                record.updated_at = now;
                self.store.with_conn(|conn| model::update(conn, &record))?;
                record
            }
            None => {
                let record = model::ModelRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    provider_id: input.provider_id.clone(),
                    name: name.clone(),
                    display_name: if input.display_name.trim().is_empty() {
                        name
                    } else {
                        input.display_name.trim().to_string()
                    },
                    context_window: input.context_window,
                    temperature: input.temperature,
                    is_default: input.is_default,
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.store.with_conn(|conn| model::insert(conn, &record))?;
                record
            }
        };

        if record.is_default {
            self.store
                .with_conn(|conn| model::clear_default(conn, &record.provider_id, &record.id))?;
        }
        Ok(to_model_dto(&record))
    }

    pub fn delete_model(&self, id: &str) -> AppResult<()> {
        let affected = self.store.with_conn(|conn| model::delete(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("模型 {id}")));
        }
        Ok(())
    }

    /// 拉取供应商 `/models` 列表，供设置页一键导入。
    pub fn fetch_remote_models(&self, provider_id: &str) -> AppResult<Vec<RemoteModelDto>> {
        let record = self
            .store
            .with_conn(|conn| provider::find(conn, provider_id))?
            .ok_or_else(|| AppError::NotFound(format!("供应商 {provider_id}")))?;
        let gateway = self.gateway_for(&record)?;
        let mut models = gateway.list_models()?;
        models.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(models)
    }

    // ---------- book / chapter ----------

    pub fn books(&self) -> AppResult<Vec<BookDto>> {
        let rows = self.store.with_conn(|conn| book::list(conn))?;
        Ok(rows
            .into_iter()
            .map(|row| BookDto {
                id: row.book.id,
                title: row.book.title,
                subtitle: row.book.subtitle,
                synopsis: row.book.synopsis,
                status: row.book.status,
                chapter_count: row.chapter_count,
                created_at: row.book.created_at,
                updated_at: row.book.updated_at,
            })
            .collect())
    }

    pub fn create_book(&self, input: BookInput) -> AppResult<BookDto> {
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err(AppError::Validation("书名不能为空".to_string()));
        }
        let now = now_iso();
        let record = book::BookRecord {
            id: uuid::Uuid::new_v4().to_string(),
            title,
            subtitle: input
                .subtitle
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            synopsis: input
                .synopsis
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            status: "draft".to_string(),
            created_at: now.clone(),
            updated_at: now,
        };
        self.store.with_conn(|conn| book::insert(conn, &record))?;
        // 与原型一致：新建书直接带一章空白章节，进工作台就能写。
        let chapter_now = now_iso();
        self.store.with_conn(|conn| {
            chapter::insert(
                conn,
                &chapter::ChapterRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: record.id.clone(),
                    title: "未命名".to_string(),
                    order_index: 0,
                    content: String::new(),
                    word_count: 0,
                    status: "draft".to_string(),
                    created_at: chapter_now.clone(),
                    updated_at: chapter_now.clone(),
                },
            )
        })?;
        Ok(BookDto {
            id: record.id,
            title: record.title,
            subtitle: record.subtitle,
            synopsis: record.synopsis,
            status: record.status,
            chapter_count: 1,
            created_at: record.created_at,
            updated_at: record.updated_at,
        })
    }

    pub fn delete_book(&self, id: &str) -> AppResult<()> {
        let affected = self.store.with_conn(|conn| book::delete(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("书籍 {id}")));
        }
        Ok(())
    }

    pub fn chapters(&self, book_id: &str) -> AppResult<Vec<ChapterDto>> {
        let rows = self
            .store
            .with_conn(|conn| chapter::list_by_book(conn, book_id))?;
        Ok(rows.into_iter().map(to_chapter_dto).collect())
    }

    /// 新建章节：排序号接在现有章节之后，默认标题「未命名」。
    pub fn create_chapter(&self, book_id: &str, title: Option<String>) -> AppResult<ChapterDto> {
        let exists = self
            .store
            .with_conn(|conn| book::find(conn, book_id))?
            .is_some();
        if !exists {
            return Err(AppError::NotFound(format!("书籍 {book_id}")));
        }
        let title = title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "未命名".to_string());
        let now = now_iso();
        let record = self.store.with_conn(|conn| {
            let order_index = chapter::next_order_index(conn, book_id)?;
            let record = chapter::ChapterRecord {
                id: uuid::Uuid::new_v4().to_string(),
                book_id: book_id.to_string(),
                title,
                order_index,
                content: String::new(),
                word_count: 0,
                status: "draft".to_string(),
                created_at: now.clone(),
                updated_at: now.clone(),
            };
            chapter::insert(conn, &record)?;
            Ok(record)
        })?;
        Ok(to_chapter_dto(record))
    }

    /// 增量更新章节；正文变化时按“非空白字符数”重算字数。
    pub fn update_chapter(&self, id: &str, input: ChapterUpdate) -> AppResult<ChapterDto> {
        if let Some(title) = input.title.as_ref() {
            if title.trim().is_empty() {
                return Err(AppError::Validation("章节标题不能为空".to_string()));
            }
        }
        if let Some(status) = input.status.as_ref() {
            if !matches!(status.as_str(), "draft" | "revise" | "final") {
                return Err(AppError::Validation(format!("未知章节状态：{status}")));
            }
        }
        let word_count = input.content.as_ref().map(|text| count_words(text));
        let updated_at = now_iso();
        let affected = self.store.with_conn(|conn| {
            chapter::update(
                conn,
                id,
                input.content.as_deref(),
                word_count,
                input.title.as_deref().map(str::trim),
                input.status.as_deref(),
                &updated_at,
            )
        })?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("章节 {id}")));
        }
        let record = self
            .store
            .with_conn(|conn| chapter::find(conn, id))?
            .ok_or_else(|| AppError::NotFound(format!("章节 {id}")))?;
        Ok(to_chapter_dto(record))
    }

    // ---------- agent ----------

    pub fn generate(&self, request: AgentRequest) -> AppResult<AgentResponse> {
        if request.prompt.trim().is_empty() {
            return Err(AppError::Validation("提示词不能为空".to_string()));
        }
        let (provider_record, model_record) =
            self.resolve_model(request.model_id.as_deref(), request.provider_id.as_deref())?;
        let gateway = self.gateway_for(&provider_record)?;

        let service = AgentService::new(gateway);
        let task = AgentTask {
            model: model_record.name,
            temperature: model_record.temperature,
            context_window: model_record.context_window,
            system: request.system,
            prompt: request.prompt,
            mode: request.mode,
        };
        let outcome = service.run(task)?;
        Ok(AgentResponse {
            content: outcome.content,
            mode: outcome.mode,
            steps: outcome.steps,
        })
    }

    /// 先用指定模型，其次默认模型，最后取第一个可用模型。
    fn resolve_model(
        &self,
        model_id: Option<&str>,
        provider_id: Option<&str>,
    ) -> AppResult<(provider::ProviderRecord, model::ModelRecord)> {
        self.store.with_conn(|conn| {
            let model_record = match (model_id, provider_id) {
                (Some(model_id), _) => model::find(conn, model_id)?
                    .ok_or_else(|| AppError::NotFound(format!("模型 {model_id}")))?,
                (None, Some(provider_id)) => {
                    let models = model::list_all(conn)?;
                    models
                        .into_iter()
                        .find(|m| m.provider_id == provider_id && m.is_default)
                        .or_else(|| {
                            let all = model::list_all(conn).unwrap_or_default();
                            all.into_iter().find(|m| m.provider_id == provider_id)
                        })
                        .ok_or_else(|| AppError::NotFound("该供应商下的模型".to_string()))?
                }
                (None, None) => {
                    let models = model::list_all(conn)?;
                    models
                        .iter()
                        .find(|m| m.is_default)
                        .cloned()
                        .or_else(|| models.into_iter().next())
                        .ok_or_else(|| {
                            AppError::MissingModel(
                                "还没有配置模型，请先到设置页添加".to_string(),
                            )
                        })?
                }
            };
            let provider_record = provider::find(conn, &model_record.provider_id)?
                .ok_or_else(|| AppError::NotFound("模型对应的供应商".to_string()))?;
            Ok((provider_record, model_record))
        })
    }

    fn gateway_for(&self, record: &provider::ProviderRecord) -> AppResult<OpenAiCompatibleGateway> {
        let api_key = match record.api_key_ref {
            // 本地网关（如 Ollama）允许不带 Key。
            None => String::new(),
            Some(_) => self
                .secrets
                .get(&record.id)?
                .filter(|key| !key.trim().is_empty())
                .ok_or_else(|| {
                    AppError::InvalidKey(format!(
                        "供应商「{}」没有可用的 API Key，请到设置页填写",
                        record.name
                    ))
                })?,
        };
        Ok(OpenAiCompatibleGateway::new(
            record.base_url.clone(),
            api_key,
        ))
    }

    // ---------- 流式生成 ----------

    /// direct 生成：装配上下文 → 流式调用 → 落用量。中断时返回已生成的部分内容。
    pub fn generate_stream(
        &self,
        generation_id: &str,
        request: &GenerationRequest,
        on_delta: &mut dyn FnMut(&str),
    ) -> AppResult<GenerationResult> {
        if request.action == GenerationAction::Chat && request.prompt.trim().is_empty() {
            return Err(AppError::Validation("消息不能为空".to_string()));
        }

        let (book_record, chapter_record) = self.store.with_conn(|conn| {
            let book_row = book::find(conn, &request.book_id)?
                .ok_or_else(|| AppError::NotFound(format!("书籍 {}", request.book_id)))?;
            let chapter_record = chapter::find(conn, &request.chapter_id)?
                .ok_or_else(|| AppError::NotFound(format!("章节 {}", request.chapter_id)))?;
            if chapter_record.book_id != book_row.book.id {
                return Err(AppError::Validation("章节不属于这本书".to_string()));
            }
            Ok((book_row.book, chapter_record))
        })?;

        let (provider_record, model_record) =
            self.resolve_model(request.model_id.as_deref(), None)?;
        let gateway = self.gateway_for(&provider_record)?;

        // 优先用前端未落库的正文，保证续写接的是最新一段。
        let content = request
            .chapter_content
            .clone()
            .unwrap_or_else(|| chapter_record.content.clone());
        let context = ChapterContext {
            book_title: book_record.title,
            synopsis: book_record.synopsis,
            chapter_title: chapter_record.title,
            chapter_index: chapter_record.order_index + 1,
            word_count: count_words(&content),
            chapter_content: content,
        };
        let messages = build_generation_messages(
            &context,
            request.action,
            &request.prompt,
            request.selection.as_deref(),
            &request.history,
        );
        let messages = crate::llm::fit_context(messages, model_record.context_window);
        let prompt_text = messages
            .iter()
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");

        let token = Arc::new(AtomicBool::new(false));
        {
            let mut registry = self
                .cancellations
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            registry.insert(generation_id.to_string(), Arc::clone(&token));
        }

        let started = Instant::now();
        let outcome = gateway.chat_stream(
            ChatRequest {
                model: model_record.name.clone(),
                temperature: model_record.temperature,
                messages,
            },
            &mut |delta| {
                if token.load(Ordering::Relaxed) {
                    return false;
                }
                on_delta(delta);
                true
            },
        );
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let cancelled = token.load(Ordering::Relaxed);

        {
            let mut registry = self
                .cancellations
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            registry.remove(generation_id);
        }

        let prompt_tokens = estimate_tokens(&prompt_text) as u32;
        match outcome {
            Ok(response) => {
                let prompt_tokens = response.prompt_tokens.unwrap_or(prompt_tokens);
                let completion_tokens = response
                    .completion_tokens
                    .unwrap_or_else(|| estimate_tokens(&response.content) as u32);
                let usage_id = self.record_usage(
                    &provider_record,
                    &model_record,
                    request,
                    if cancelled { "cancelled" } else { "ok" },
                    prompt_tokens,
                    completion_tokens,
                )?;
                Ok(GenerationResult {
                    content: response.content,
                    model: model_record.name,
                    prompt_tokens,
                    completion_tokens,
                    elapsed_ms,
                    usage_id,
                    cancelled,
                })
            }
            Err(error) => {
                // 请求已经发出但失败，也留一条 error 用量，方便之后排查。
                let _ = self.record_usage(
                    &provider_record,
                    &model_record,
                    request,
                    "error",
                    prompt_tokens,
                    0,
                );
                Err(error)
            }
        }
    }

    /// 标记中断：流读取循环会在下一个增量处停下，并保留已生成内容。
    pub fn cancel_generation(&self, generation_id: &str) {
        let registry = self
            .cancellations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(token) = registry.get(generation_id) {
            token.store(true, Ordering::Relaxed);
        }
    }

    pub fn recent_usage(&self, limit: usize) -> AppResult<Vec<UsageDto>> {
        let rows = self
            .store
            .with_conn(|conn| usage::list_recent(conn, limit.clamp(1, 200)))?;
        Ok(rows
            .into_iter()
            .map(|record| UsageDto {
                id: record.id,
                provider_id: record.provider_id,
                model_id: record.model_id,
                model_name: record.model_name,
                book_id: record.book_id,
                chapter_id: record.chapter_id,
                action: record.action,
                status: record.status,
                prompt_tokens: record.prompt_tokens,
                completion_tokens: record.completion_tokens,
                total_tokens: record.total_tokens,
                created_at: record.created_at,
            })
            .collect())
    }

    fn record_usage(
        &self,
        provider_record: &provider::ProviderRecord,
        model_record: &model::ModelRecord,
        request: &GenerationRequest,
        status: &str,
        prompt_tokens: u32,
        completion_tokens: u32,
    ) -> AppResult<String> {
        let record = usage::UsageRecord {
            id: uuid::Uuid::new_v4().to_string(),
            provider_id: Some(provider_record.id.clone()),
            model_id: Some(model_record.id.clone()),
            model_name: model_record.name.clone(),
            book_id: Some(request.book_id.clone()),
            chapter_id: Some(request.chapter_id.clone()),
            action: request.action.as_str().to_string(),
            status: status.to_string(),
            prompt_tokens: prompt_tokens as i64,
            completion_tokens: completion_tokens as i64,
            total_tokens: (prompt_tokens + completion_tokens) as i64,
            created_at: now_iso(),
        };
        let id = record.id.clone();
        self.store.with_conn(|conn| usage::insert(conn, &record))?;
        Ok(id)
    }
}

fn to_provider_dto(record: &provider::ProviderRecord) -> ProviderDto {
    ProviderDto {
        id: record.id.clone(),
        name: record.name.clone(),
        kind: record.kind.clone(),
        base_url: record.base_url.clone(),
        has_api_key: record.api_key_ref.is_some(),
        created_at: record.created_at.clone(),
        updated_at: record.updated_at.clone(),
    }
}

fn to_model_dto(record: &model::ModelRecord) -> ModelDto {
    ModelDto {
        id: record.id.clone(),
        provider_id: record.provider_id.clone(),
        name: record.name.clone(),
        display_name: record.display_name.clone(),
        context_window: record.context_window,
        temperature: record.temperature,
        is_default: record.is_default,
    }
}

fn to_chapter_dto(record: chapter::ChapterRecord) -> ChapterDto {
    ChapterDto {
        id: record.id,
        book_id: record.book_id,
        title: record.title,
        order_index: record.order_index,
        content: record.content,
        word_count: record.word_count,
        status: record.status,
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}

/// 与原型一致的口径：去掉所有空白字符后的字符数。
fn count_words(text: &str) -> i64 {
    text.chars().filter(|c| !c.is_whitespace()).count() as i64
}
