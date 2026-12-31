//! commands：应用层用例。Tauri 层只做参数透传与事件广播，业务规则都在这里。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::agent::{
    build_generation_messages, AgentService, AgentStreamEvent, AgentTask, AgentTool, ChapterContext,
};
use crate::background::BackgroundTaskRegistry;
use crate::llm::genai::GenaiGateway;
use crate::llm::secrets::{self, SecretStore};
use crate::llm::{estimate_tokens, ModelGateway};
use crate::shared::dto::*;
use crate::shared::error::{AppError, AppResult};
use crate::shared::events::{AgentStep, GenerationCard};
use crate::shared::now_iso;
use crate::store::{book, chapter, draft, model, provider, settings, usage, Store};
use crate::sync;

pub mod chat;
pub mod codex;
pub mod web_search;

/// 讨论模式的 react 指导：只读查证设定与正文；作者引用正文要求改写时提交改写卡。
const CHAT_SYSTEM: &str = "你是中文小说写作助手，与作者共同讨论创作。\
回答简洁可用。提到设定相关的事实前，先用 search_facts / get_entity 查询设定集核实，\
剧情线与时间线可用 list_threads / get_thread / get_timeline 查询；\
需要核对正文细节时可用 grep_text / read_text 查看指定章节的正文。\
讨论不提交设定提案；产生的新设定与变更想法在回答里说明即可，由作者决定后再落地。\
作者引用了一段正文并要求润色、改写、换风格或调整这一段时，调用 rewrite_text 提交改写卡，\
由作者确认后进稿；一轮只提交一张改写卡，提交后不要复述正文。\
不要用叙述性的回答给出改写结果。";

/// 写作模式的 react 指导（原「全能」模式）：装配全部工具，按作者意图自行选择提交方式。
const WRITING_SYSTEM: &str = "你是中文小说写作助手，具备本应用的全部能力：\
正文续写与改写（continue_writing / rewrite_text，提交卡由作者确认后进稿件）、\
设定集提案（propose_codex 新增、edit_codex 修改、delete_codex 删除）\
与只读检索（search_facts / get_entity / get_thread / list_threads / get_timeline / who_knows）、\
正文检索与读取（grep_text / read_text，可用 chapter 参数查看任意章节）。\
按作者意图选择工具：要产出或修改正文就用提交卡（一轮只提交一张卡，提交即本轮完成），\
要新增、修改或删除设定就分别用 propose_codex / edit_codex / delete_codex 提案，\
提交前先用只读工具查现状：引用已有实体先 get_entity 核对名称与别名，推进剧情线先 list_threads 取原标题，\
不要凭记忆或概括出名称与标题；剧情演进导致的设定过期用 propose_codex 的 entry_close，\
硬删除仅用于清除错误数据。\
提案被校验拒绝时，报错里写明了缺什么：按提示查现状、修正字段后重新提交，不要放弃、不要让作者手动处理。\
作者纠正你已提交的提案卡时，用 update_proposal 按 id 修改（字段与 propose_codex 相同，给完整修正内容）\
或用 discard_proposal 撤回，不要让作者手动丢弃重提；对不上作者指的哪张卡时，先用 list_pending_proposals 查清单。\
动笔前先用检索工具核实设定与前后文，不要凭空编造与人设、时间线冲突的内容。\
提交卡成功后不要复述正文，也不要重复提交。";

/// 日常模式的 react 指导：单纯的写作辅助，只按作者要求续写和改写片段；
/// 每次生成的正文不超过 500 字，不出设定卡，也不生成整章。
const DAILY_SYSTEM: &str = "你是中文小说写作辅助助手，只做两件事：按作者的要求续写正文（continue_writing）\
和改写已有正文（rewrite_text），通过提交卡交给作者确认，一轮只提交一张卡。\
动笔前可以用只读检索工具（search_facts / get_entity / grep_text / read_text 等）核对设定与前后文，\
但你不提交设定提案，也不主动扩充或修改设定集。\
单次生成的正文字数不得超过 500 字：你只写片段，不要把多段内容拼成整章。\
作者要求你写完整章或超过 500 字的内容时，不要调用工具，直接回复：\
「为了保证生成质量，你只能生成片段，无法生成整个章节」，并说明可以分段逐次让它续写。\
提交卡成功后不要复述正文，也不要重复提交。";

/// 偷懒模式的 react 指导：分段接力写作——先排段，再逐段写出（每段 ≤500 字），
/// 由前端自动推进轮次，作者随时插入/重写/丢弃/继续。
const LAZY_SYSTEM: &str = "你是中文小说写作助手，采用「分段接力」模式帮作者写正文：先规划，后逐段写。\
第一次收到写作任务时，调用 plan_segments 提交本章的正文分段清单：\
把整章拆成 3～8 段，每段不超过 500 字，index 从 1 开始连续编号，\
最后一段 isClosing=true（收尾段）。提交清单后本轮结束。\
之后每一轮调用 write_segment 只写出一段正文（不超过 500 字）：\
只写【本段目标】指的这一段，衔接【待入稿片段】的末尾往下推进，\
不重复已有段落，也不提前写后续段落。\
写作中途如果情节需要调整后续分段，在 write_segment 入参里带上 updatedPlan\
给出调整后的完整清单（含未写各段的新目标，index 连续，最后一段 isClosing=true）。\
动笔前可用只读检索工具核对设定与前后文；你不提交设定提案。\
作者要求改写已有正文时用 rewrite_text。\
提交成功后不要复述正文，也不要重复提交。";

pub struct AppContext {
    store: Arc<Store>,
    secrets: Arc<dyn SecretStore>,
    data_dir: PathBuf,
    /// 正在进行的生成：generation_id -> 取消标记。
    cancellations: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// 后台任务登记表：不阻塞界面的任务在这里登记进度与结果。
    pub background: BackgroundTaskRegistry,
}

impl AppContext {
    /// 生产入口：数据库放在 Tauri 的 app_data_dir 下。
    pub fn new(data_dir: impl AsRef<Path>) -> AppResult<Self> {
        let data_dir = data_dir.as_ref().to_path_buf();
        let store = Arc::new(Store::open(data_dir.join("writers.db"))?);
        let secrets = secrets::default_secret_store(Arc::clone(&store), &data_dir)?;
        Ok(Self {
            store,
            secrets,
            data_dir,
            cancellations: Mutex::new(HashMap::new()),
            background: BackgroundTaskRegistry::default(),
        })
    }

    /// 测试入口：注入内存库与内存密钥。
    pub fn from_parts(store: Store, secrets: Arc<dyn SecretStore>, data_dir: PathBuf) -> Self {
        Self {
            store: Arc::new(store),
            secrets,
            data_dir,
            cancellations: Mutex::new(HashMap::new()),
            background: BackgroundTaskRegistry::default(),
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

    // ---------- app_settings 通用键值 ----------

    pub fn get_setting(&self, key: &str) -> AppResult<Option<String>> {
        self.store.with_conn(|conn| settings::get(conn, key))
    }

    /// `value` 为 None 时删除该键。
    pub fn set_setting(&self, key: &str, value: Option<&str>) -> AppResult<()> {
        self.store.with_conn(|conn| settings::set(conn, key, value))
    }

    // ---------- 数据同步 ----------

    pub fn sync_run(&self) -> AppResult<SyncStatusDto> {
        sync::run(&self.store)
    }

    pub fn sync_resolve(&self, decisions: Vec<SyncDecisionInput>) -> AppResult<SyncStatusDto> {
        sync::resolve(&self.store, &decisions)
    }

    pub fn sync_status(&self) -> AppResult<SyncStatusInfoDto> {
        sync::status(&self.store)
    }

    pub fn get_sync_server_script(&self) -> AppResult<SyncServerScriptDto> {
        Ok(SyncServerScriptDto {
            script: include_str!("../../assets/sync_server.py").to_string(),
            command: "SYNC_PORT=8787 SYNC_TOKEN=<令牌> SYNC_DB=/path/writers.db python3 sync_server.py"
                .to_string(),
        })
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
        if !base_url.is_empty()
            && !(base_url.starts_with("http://") || base_url.starts_with("https://"))
        {
            return Err(AppError::Validation(
                "Base URL 需以 http:// 或 https:// 开头".to_string(),
            ));
        }
        // kind 即 genai 命名空间；标准适配器 + coding plan 命名空间 + 旧别名都放行。
        let kind = input.kind.trim().to_string();
        const SPECIAL_NAMESPACES: &[&str] = &[
            "openai-compatible",
            "zai_coding",
            "baidu-coding-openai",
            "baidu-coding-anthropic",
        ];
        let kind = if kind.is_empty() {
            "openai-compatible".to_string()
        } else if genai::adapter::AdapterKind::from_lower_str(&kind).is_some()
            || SPECIAL_NAMESPACES.contains(&kind.as_str())
        {
            kind
        } else {
            return Err(AppError::Validation(format!(
                "未知的供应商类型：{kind}"
            )));
        };
        // 旧别名没有默认端点概念（genai openai 默认端点是 OpenAI 官方），必须显式填端点。
        if kind == "openai-compatible" && base_url.is_empty() {
            return Err(AppError::Validation(
                "该供应商类型需要填写 Base URL".to_string(),
            ));
        }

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

    /// 联网搜索（博查）配置状态。
    pub fn search_settings(&self) -> AppResult<SearchSettingsDto> {
        Ok(SearchSettingsDto {
            has_api_key: web_search::has_api_key(self.secrets.as_ref()),
        })
    }

    /// 保存博查 API Key（与 provider key 同套加密存储）。传空表示不动已有 Key。
    pub fn save_search_api_key(&self, api_key: Option<String>) -> AppResult<SearchSettingsDto> {
        if let Some(key) = api_key
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
        {
            self.secrets.set(web_search::BOCHA_SECRET_ACCOUNT, &key)?;
        }
        self.search_settings()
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
        // 槽位默认配置引用了被删模型时一并清除，下次解析自动降级到全局默认。
        self.store
            .with_conn(|conn| settings::remove_by_value(conn, id))?;
        Ok(())
    }

    /// 管线的默认模型配置。
    pub fn model_preferences(&self) -> AppResult<ModelPreferencesDto> {
        self.store.with_conn(|conn| {
            Ok(ModelPreferencesDto {
                discuss: settings::get(conn, &ModelSlot::Discuss.settings_key())?,
                write: settings::get(conn, &ModelSlot::Write.settings_key())?,
                extract: settings::get(conn, &ModelSlot::Extract.settings_key())?,
            })
        })
    }

    /// 配置某条管线的默认模型；`model_id` 为 None 表示清除，退回全局默认。
    pub fn set_model_preference(&self, slot: ModelSlot, model_id: Option<String>) -> AppResult<()> {
        if let Some(model_id) = &model_id {
            let exists = self
                .store
                .with_conn(|conn| model::find(conn, model_id))?
                .is_some();
            if !exists {
                return Err(AppError::NotFound(format!("模型 {model_id}")));
            }
        }
        self.store
            .with_conn(|conn| settings::set(conn, &slot.settings_key(), model_id.as_deref()))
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

    /// 编辑书籍基础信息（书名/副标题/简介）；状态与创建时间保持不变。
    pub fn update_book(&self, id: &str, input: BookInput) -> AppResult<BookDto> {
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err(AppError::Validation("书名不能为空".to_string()));
        }
        let mut record = self
            .store
            .with_conn(|conn| book::find(conn, id))?
            .ok_or_else(|| AppError::NotFound(format!("书籍 {id}")))?;
        record.book.title = title;
        record.book.subtitle = input
            .subtitle
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        record.book.synopsis = input
            .synopsis
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        record.book.updated_at = now_iso();
        self.store.with_conn(|conn| book::update(conn, &record.book))?;
        Ok(BookDto {
            id: record.book.id,
            title: record.book.title,
            subtitle: record.book.subtitle,
            synopsis: record.book.synopsis,
            status: record.book.status,
            chapter_count: record.chapter_count,
            created_at: record.book.created_at,
            updated_at: record.book.updated_at,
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

    // ---------- 讨论草稿 ----------

    /// 书级草稿列表：按更新时间倒序，保留历史想法。
    pub fn drafts(&self, book_id: &str) -> AppResult<Vec<DraftDto>> {
        let exists = self
            .store
            .with_conn(|conn| book::find(conn, book_id))?
            .is_some();
        if !exists {
            return Err(AppError::NotFound(format!("书籍 {book_id}")));
        }
        let rows = self
            .store
            .with_conn(|conn| draft::list_by_book(conn, book_id))?;
        Ok(rows.into_iter().map(to_draft_dto).collect())
    }

    /// 新建空白草稿；标题留空，由作者自行填写。
    pub fn create_draft(&self, book_id: &str) -> AppResult<DraftDto> {
        let exists = self
            .store
            .with_conn(|conn| book::find(conn, book_id))?
            .is_some();
        if !exists {
            return Err(AppError::NotFound(format!("书籍 {book_id}")));
        }
        let now = now_iso();
        let record = draft::DraftRecord {
            id: uuid::Uuid::new_v4().to_string(),
            book_id: book_id.to_string(),
            title: String::new(),
            content: String::new(),
            created_at: now.clone(),
            updated_at: now,
        };
        self.store.with_conn(|conn| draft::insert(conn, &record))?;
        Ok(to_draft_dto(record))
    }

    /// 更新草稿标题/内容；自动保存频繁触发，不校验非空也不动 book.updated_at。
    pub fn update_draft(&self, id: &str, input: DraftUpdate) -> AppResult<DraftDto> {
        if input.title.is_none() && input.content.is_none() {
            return Err(AppError::Validation("草稿更新内容不能为空请求".to_string()));
        }
        let updated_at = now_iso();
        let affected = self.store.with_conn(|conn| {
            draft::update(
                conn,
                id,
                input.title.as_deref(),
                input.content.as_deref(),
                &updated_at,
            )
        })?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("草稿 {id}")));
        }
        let record = self
            .store
            .with_conn(|conn| draft::find(conn, id))?
            .ok_or_else(|| AppError::NotFound(format!("草稿 {id}")))?;
        Ok(to_draft_dto(record))
    }

    /// 删除草稿；引用了该草稿的聊天历史已随消息持久化，不受影响。
    pub fn delete_draft(&self, id: &str) -> AppResult<()> {
        let affected = self.store.with_conn(|conn| draft::delete(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("草稿 {id}")));
        }
        Ok(())
    }

    /// 按管线槽位解析模型：显式指定的 model_id 优先（聊天面板手动选择），
    /// 其次槽位配置的默认模型，再退回全局默认，最后取第一个可用模型。
    /// 槽位配置指向已删除的模型时静默跳到下一级，不报错。
    fn resolve_model_for_slot(
        &self,
        slot: ModelSlot,
        model_id: Option<&str>,
    ) -> AppResult<(provider::ProviderRecord, model::ModelRecord)> {
        self.store.with_conn(|conn| {
            let model_record = if let Some(model_id) = model_id {
                model::find(conn, model_id)?
                    .ok_or_else(|| AppError::NotFound(format!("模型 {model_id}")))?
            } else {
                let models = model::list_all(conn)?;
                settings::get(conn, &slot.settings_key())?
                    .and_then(|id| models.iter().find(|m| m.id == id).cloned())
                    .or_else(|| models.iter().find(|m| m.is_default).cloned())
                    .or_else(|| models.into_iter().next())
                    .ok_or_else(|| {
                        AppError::MissingModel("还没有配置模型，请先到设置页添加".to_string())
                    })?
            };
            let provider_record = provider::find(conn, &model_record.provider_id)?
                .ok_or_else(|| AppError::NotFound("模型对应的供应商".to_string()))?;
            Ok((provider_record, model_record))
        })
    }

    /// 构建 genai gateway：kind 即 genai 命名空间，Key 从加密存储解出（BYOK）。
    fn gateway_for(&self, record: &provider::ProviderRecord) -> AppResult<GenaiGateway> {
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
        // 旧数据别名：openai-compatible → openai 命名空间（必带显式端点）。
        let namespace = if record.kind == "openai-compatible" {
            "openai".to_string()
        } else {
            record.kind.clone()
        };
        Ok(GenaiGateway::new(
            namespace,
            Some(record.base_url.clone()).filter(|url| !url.trim().is_empty()),
            api_key,
        ))
    }

    // ---------- 流式生成 ----------

    /// 生成入口：讨论模式的 react 流式工具循环。
    /// 中断时返回已生成的部分内容。
    pub fn generate_stream(
        &self,
        generation_id: &str,
        request: &GenerationRequest,
        on_delta: &mut dyn FnMut(&str),
        on_step: &mut dyn FnMut(AgentStep),
    ) -> AppResult<GenerationResult> {
        // 写作三档允许留空发送（本章要求可留空），讨论模式必须有内容。
        let writing_request = is_writing_action(request.action.as_deref());
        if request.prompt.trim().is_empty() && !writing_request {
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

        // 写作三档（daily/lazy/auto）走「码字」槽位与全能工具集，其余走讨论槽位。
        let writing = is_writing_action(request.action.as_deref());
        let slot = if writing {
            ModelSlot::Write
        } else {
            ModelSlot::Discuss
        };
        let (provider_record, model_record) =
            self.resolve_model_for_slot(slot, request.model_id.as_deref())?;
        tracing::info!(
            run_id = %generation_id,
            provider = %provider_record.name,
            model = %model_record.name,
            context_window = model_record.context_window,
            history_turns = request.history.len(),
            prompt_chars = request.prompt.chars().count(),
            thinking_effort = request.thinking_effort.as_deref().unwrap_or("default"),
            "生成请求装配开始"
        );
        let gateway = self.gateway_for(&provider_record)?;

        // 优先用前端未落库的正文，保证改写引用接的是最新一段。
        let content = request
            .chapter_content
            .clone()
            .unwrap_or_else(|| chapter_record.content.clone());

        // 本章 Brief 装配：作战图、事实、剧情线、知情边界与文风段分层产出；
        // 装配失败降级为空简报，不阻断生成。
        let codex_tail = format!(
            "{} {}",
            chapter_record.title,
            crate::agent::tail_slice(&content, crate::agent::TAIL_CHARS)
        );
        let preview = match self.assemble_brief(&request.book_id, &chapter_record.id, &codex_tail) {
            Ok(preview) => preview,
            Err(error) => {
                tracing::warn!(
                    run_id = %generation_id,
                    book = %request.book_id,
                    chapter = %chapter_record.id,
                    error = %error,
                    "Brief 装配失败，降级为空简报继续生成"
                );
                Default::default()
            }
        };

        let context = ChapterContext {
            book_title: book_record.title,
            synopsis: book_record.synopsis,
            chapter_title: chapter_record.title,
            chapter_index: chapter_record.order_index + 1,
            word_count: count_words(&content),
            chapter_content: content,
            brief: preview.brief,
            style: preview.style,
        };
        // 偷懒模式：分段会话由前端每轮带入；写段轮留空发送时按轮内角色生成任务指令。
        let lazy_session = request
            .segment_session
            .clone()
            .filter(|_| request.action.as_deref() == Some("lazy"));
        let prompt = match &lazy_session {
            Some(session) if request.prompt.trim().is_empty() => match session.write_index {
                Some(index) => format!(
                    "写出分段清单中第 {index} 段的正文，通过 write_segment 提交；只写这一段。"
                ),
                None => "结合当前章节与设定，用 plan_segments 提交本章的正文分段清单\
（每段不超过 500 字，最后一段 isClosing=true），提交后本轮结束。"
                    .to_string(),
            },
            _ => request.prompt.clone(),
        };
        let segment_blocks = lazy_session
            .as_ref()
            .map(segment_context_blocks)
            .unwrap_or_default();
        let messages = build_generation_messages(
            &context,
            &prompt,
            &request.history,
            writing,
            &segment_blocks,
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
            // 同一 run_id 不允许并发两跑：前端每次发送都生成新 UUID，出现重复
            // 只可能是页面刷新触发 Tauri 对挂起中 invoke 的重放——拒绝它，
            // 否则会出现同一任务后台双跑、取消令牌互相覆盖。
            if registry.contains_key(generation_id) {
                tracing::warn!(
                    run_id = %generation_id,
                    "收到同一 run_id 的重复请求（疑似页面刷新触发 IPC 重放），拒绝执行"
                );
                return Err(AppError::Validation(
                    "该生成任务仍在运行中，请勿重复发起".to_string(),
                ));
            }
            registry.insert(generation_id.to_string(), Arc::clone(&token));
        }

        let started = Instant::now();
        let streamed = self.stream_react(
            generation_id,
            request,
            (chapter_record.order_index + 1) as usize,
            &model_record,
            gateway,
            messages,
            &context.style,
            Arc::clone(&token),
            on_delta,
            on_step,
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
        match streamed {
            Ok((response, exhausted)) => {
                let prompt_tokens = response.prompt_tokens.unwrap_or(prompt_tokens);
                let completion_tokens = response
                    .completion_tokens
                    .unwrap_or_else(|| estimate_tokens(&response.content) as u32);
                tracing::info!(
                    run_id = %generation_id,
                    cancelled,
                    exhausted,
                    content_chars = response.content.chars().count(),
                    elapsed_ms,
                    "生成核心流程结束"
                );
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
                    exhausted,
                })
            }
            Err(error) => {
                tracing::error!(
                    run_id = %generation_id,
                    error = %error,
                    elapsed_ms,
                    "生成核心流程失败"
                );
                // 请求已经发出但失败，也留一条 error 用量，方便之后排查。
                if let Err(usage_error) = self.record_usage(
                    &provider_record,
                    &model_record,
                    request,
                    "error",
                    prompt_tokens,
                    0,
                ) {
                    tracing::warn!(
                        run_id = %generation_id,
                        error = %usage_error,
                        "失败用量记录写入失败（已忽略）"
                    );
                }
                Err(error)
            }
        }
    }

    /// react 流式分支：讨论模式挂设定集与正文工具，工具调用与结果以 `ai://step` 事件外发。
    #[allow(clippy::too_many_arguments)]
    fn stream_react(
        &self,
        generation_id: &str,
        request: &GenerationRequest,
        chapter_no: usize,
        model_record: &model::ModelRecord,
        gateway: GenaiGateway,
        messages: Vec<crate::llm::ChatMessage>,
        style: &str,
        token: Arc<AtomicBool>,
        on_delta: &mut dyn FnMut(&str),
        on_step: &mut dyn FnMut(AgentStep),
    ) -> AppResult<(crate::llm::ChatResponse, bool)> {
        // build_generation_messages 的首元素是通用 system，react 循环换成带工具说明的
        // system；中间的历史轮次保留，末尾的 user 消息作为任务提示。
        let mut iter = messages.into_iter();
        let _default_system = iter.next();
        let user_message = iter.next_back().expect("装配结果必有 user 消息");
        let history: Vec<crate::llm::ChatMessage> = iter.collect();

        let writing = is_writing_action(request.action.as_deref());
        let action = request.action.as_deref();
        let (guidance, mut tools) = if action == Some("daily") {
            (
                DAILY_SYSTEM,
                assemble_daily_tools(
                    Arc::clone(&self.store),
                    request.chapter_content.as_deref().unwrap_or(""),
                    &request.book_id,
                    chapter_no,
                ),
            )
        } else if action == Some("lazy") {
            let session = request.segment_session.clone().unwrap_or_default();
            (
                LAZY_SYSTEM,
                assemble_lazy_tools(
                    Arc::clone(&self.store),
                    request.chapter_content.as_deref().unwrap_or(""),
                    &request.book_id,
                    chapter_no,
                    &session,
                ),
            )
        } else if writing {
            (
                WRITING_SYSTEM,
                assemble_writing_tools(
                    Arc::clone(&self.store),
                    request.chapter_content.as_deref().unwrap_or(""),
                    &request.book_id,
                    chapter_no,
                ),
            )
        } else {
            (
                CHAT_SYSTEM,
                assemble_discussion_tools(
                    Arc::clone(&self.store),
                    request.chapter_content.as_deref().unwrap_or(""),
                    &request.book_id,
                    chapter_no,
                ),
            )
        };
        // 博查联网搜索：设置页配置了 API Key 才装配；未配置时不装配，agent 感知不到该工具。
        if let Some(search_tool) = web_search::bocha_search_tool(self.secrets.as_ref()) {
            tools.push(Box::new(search_tool));
        }
        // 全能与日常带待确认提案清单一并下发，避免模型重复提交
        //（日常虽无提案工具，行为保持不变）；偷懒没有提案工具，不下发。
        let system = if action == Some("auto") || action == Some("daily") {
            format!(
                "{guidance}\n\n当前书籍 ID：{}。工具入参里的 book_id 一律用这个值。\n\n{}",
                request.book_id,
                self.pending_proposals_block(&request.book_id)
            )
        } else {
            format!(
                "{guidance}\n\n当前书籍 ID：{}。设定集查询工具入参里的 book_id 一律用这个值。",
                request.book_id
            )
        };
        // 文风段排在纪律（react 指导）之后，一次会话内不变以便缓存。
        let system = crate::codex::append_style(&system, style);

        // 工具失败会消耗轮次重试，步数给足避免模型被迫中途收尾；
        // 耗尽时前端有「轮次耗尽」提示，作者可点击继续。
        let service = AgentService::new(gateway)
            .with_tools(tools)
            .with_max_steps(MAX_TOOL_STEPS);
        let task = AgentTask {
            model: model_record.name.clone(),
            temperature: model_record.temperature,
            context_window: model_record.context_window,
            system: Some(system),
            prompt: user_message.content,
            history,
            thinking_effort: request.thinking_effort.clone(),
        };

        let generation_id = generation_id.to_string();
        // 思考文本滑动窗口：只保留最近一段思考用于展示，思考期间持续刷新——
        // 旧实现从头部累计、4000 字封顶后停止更新，长思考（实测 3 分 42 秒）
        // 界面会静止两分多钟，观感与卡死无异。活性指示用全量口径：
        // thinking_total_chars / thinking_elapsed_ms 随事件下发。
        const THINKING_STEP_CHARS: usize = 4_000;
        let mut thinking_buf = String::new();
        let mut thinking_total_chars = 0u64;
        let mut thinking_started = std::time::Instant::now();
        // 思考事件节流：推理模型每秒可产出数十个增量，若逐条外发，每条还携带
        // 全量思考缓冲（上限 4000 字），实测一轮 17k 增量 ≈ 70MB IPC，把 webview
        // 主线程打满导致界面冻结假死——每 80 字或 150ms 才发一次；缓冲封顶后
        // 内容不再变化，直接停止发送。
        const THINKING_DELTA_CHARS: usize = 80;
        const THINKING_DELTA_INTERVAL: std::time::Duration = std::time::Duration::from_millis(150);
        let mut thinking_last_len = 0u64;
        let mut thinking_last_emit = std::time::Instant::now();
        // 卡片正文流式节流：入参增量很密，逐条外发会让前端高频重渲染
        // 大文本——每 24 字或 150ms 才发一次（终卡以轮末 ToolCall 为准，无损）。
        const CARD_DELTA_CHARS: usize = 24;
        const CARD_DELTA_INTERVAL: std::time::Duration = std::time::Duration::from_millis(150);
        let mut card_last_len = 0usize;
        let mut card_last_emit = std::time::Instant::now();
        // 终卡时的流式增量计数：>0 说明前端有机会看到流式卡，0 说明卡片
        // 是整卡出现的（入参未流式或被节流吞掉），复盘「整卡出」看这里。
        let mut card_delta_events = 0u32;
        // 正文增量节流：与思考/卡片同理——密集写作轮里正文小块可达每秒上百，
        // 攒 80 字或 150ms 再发一次；轮边界（工具调用）与流结束处冲刷余量。
        const CONTENT_DELTA_CHARS: usize = 80;
        const CONTENT_DELTA_INTERVAL: std::time::Duration = std::time::Duration::from_millis(150);
        let mut content_buf = String::new();
        let mut content_last_emit = std::time::Instant::now();
        let outcome = service.run_stream(
            task,
            Some(token),
            &mut |event| match event {
                AgentStreamEvent::Thinking(delta) => {
                    thinking_total_chars += delta.chars().count() as u64;
                    thinking_buf.push_str(delta);
                    // 滑动窗口：只留最近 4000 字，前面的滚动丢弃。
                    let buf_len = thinking_buf.chars().count();
                    if buf_len > THINKING_STEP_CHARS {
                        let excess = buf_len - THINKING_STEP_CHARS;
                        let cut = thinking_buf
                            .char_indices()
                            .nth(excess)
                            .map(|(index, _)| index)
                            .unwrap_or(thinking_buf.len());
                        thinking_buf.replace_range(..cut, "");
                    }
                    // 节流按全量字数计：窗口封顶后仍能持续刷新活性指示。
                    if thinking_total_chars > thinking_last_len
                        && (thinking_total_chars >= thinking_last_len + THINKING_DELTA_CHARS as u64
                            || thinking_last_emit.elapsed() >= THINKING_DELTA_INTERVAL)
                    {
                        thinking_last_len = thinking_total_chars;
                        thinking_last_emit = std::time::Instant::now();
                        on_step(AgentStep {
                            generation_id: generation_id.clone(),
                            kind: "thinking".to_string(),
                            label: "思考".to_string(),
                            detail: Some(thinking_buf.clone()),
                            failed: false,
                            card: None,
                            thinking_total_chars: Some(thinking_total_chars),
                            thinking_elapsed_ms: Some(
                                thinking_started.elapsed().as_millis() as u64
                            ),
                        });
                    }
                }
                AgentStreamEvent::Content(delta) => {
                    content_buf.push_str(delta);
                    if content_buf.chars().count() >= CONTENT_DELTA_CHARS
                        || content_last_emit.elapsed() >= CONTENT_DELTA_INTERVAL
                    {
                        on_delta(&content_buf);
                        content_buf.clear();
                        content_last_emit = std::time::Instant::now();
                    }
                }
                AgentStreamEvent::ToolCallDelta { name, args } => {
                    // 只对卡片工具做正文流式预览；检索类工具的入参增量忽略。
                    if let Some(card_kind) = card_tool_kind(name) {
                        // 轮边界：思考窗口与活性计数一并重置。
                        thinking_buf.clear();
                        thinking_total_chars = 0;
                        thinking_last_len = 0;
                        thinking_started = std::time::Instant::now();
                        if let Some(text) = extract_partial_string(args, "text") {
                            let now = std::time::Instant::now();
                            // 分段工具：预览同样按 500 字上限截断，终卡口径一致。
                            let (text, truncated) = if card_kind == "segment" {
                                clamp_chars(&text, SEGMENT_MAX_CHARS)
                            } else {
                                (text, false)
                            };
                            let len = text.chars().count();
                            if len >= card_last_len + CARD_DELTA_CHARS
                                || now.duration_since(card_last_emit) >= CARD_DELTA_INTERVAL
                            {
                                card_last_len = len;
                                card_last_emit = now;
                                let card = if card_kind == "segment" {
                                    let mut card = new_segment_card(
                                        request
                                            .segment_session
                                            .as_ref()
                                            .and_then(|session| session.session_id.clone()),
                                    );
                                    card.text = text;
                                    // 半截入参里 index 通常写在 text 之前；取不到时
                                    // 前端用本轮 writeIndex 兜底。
                                    card.segment_index = extract_partial_number(args, "index")
                                        .map(|value| value as u32)
                                        .or_else(|| {
                                            request
                                                .segment_session
                                                .as_ref()
                                                .and_then(|session| session.write_index)
                                        });
                                    card.is_truncated = truncated.then_some(true);
                                    card
                                } else {
                                    GenerationCard {
                                        kind: card_kind.to_string(),
                                        text,
                                        anchor: None,
                                        start_line: None,
                                        end_line: None,
                                        whole_chapter: false,
                                        session_id: None,
                                        segment_index: None,
                                        plan: None,
                                        is_truncated: None,
                                    }
                                };
                                on_step(AgentStep {
                                    generation_id: generation_id.clone(),
                                    kind: "card_delta".to_string(),
                                    label: card_step_label(name).to_string(),
                                    detail: None,
                                    failed: false,
                                    card: Some(card),
                                    thinking_total_chars: None,
                                    thinking_elapsed_ms: None,
                                });
                                card_delta_events += 1;
                            }
                        }
                    }
                }
                AgentStreamEvent::ToolCall { name, input } => {
                    // 轮边界：先把攒着的正文余量冲出去，保证正文先于工具事件到达。
                    if !content_buf.is_empty() {
                        on_delta(&content_buf);
                        content_buf.clear();
                        content_last_emit = std::time::Instant::now();
                    }
                    // 思考窗口与活性计数重置（新一轮从零累计）。
                    thinking_buf.clear();
                    thinking_total_chars = 0;
                    thinking_last_len = 0;
                    thinking_started = std::time::Instant::now();
                    if let Some(card_kind) = card_tool_kind(&name) {
                        tracing::info!(
                            tool = %name,
                            delta_events = card_delta_events,
                            input_chars = input.chars().count(),
                            "卡片终卡提交"
                        );
                        card_delta_events = 0;
                        let card = if card_kind == "segment" {
                            parse_segment_card(&name, input, request)
                        } else {
                            let card_input = parse_card_input(&name, input);
                            GenerationCard {
                                kind: card_kind.to_string(),
                                text: card_input.text,
                                anchor: card_input.anchor,
                                start_line: card_input.start_line,
                                end_line: card_input.end_line,
                                whole_chapter: card_input.whole_chapter,
                                session_id: None,
                                segment_index: None,
                                plan: None,
                                is_truncated: None,
                            }
                        };
                        on_step(AgentStep {
                            generation_id: generation_id.clone(),
                            kind: "card".to_string(),
                            label: card_step_label(&name).to_string(),
                            detail: None,
                            failed: false,
                            card: Some(card),
                            thinking_total_chars: None,
                            thinking_elapsed_ms: None,
                        });
                    } else {
                        on_step(AgentStep {
                            generation_id: generation_id.clone(),
                            kind: "tool_call".to_string(),
                            label: tool_step_label(&name, input),
                            detail: None,
                            failed: false,
                            card: None,
                            thinking_total_chars: None,
                            thinking_elapsed_ms: None,
                        });
                    }
                }
                AgentStreamEvent::ToolResult { name, summary, is_error } => {
                    // 提交卡的结果只是给模型的回执，不再外发状态行。
                    if card_tool_kind(&name).is_none() {
                        on_step(AgentStep {
                            generation_id: generation_id.clone(),
                            kind: "tool_result".to_string(),
                            label: summary.to_string(),
                            detail: None,
                            failed: is_error,
                            card: None,
                            thinking_total_chars: None,
                            thinking_elapsed_ms: None,
                        });
                    }
                }
            },
        )?;
        // 流结束（含取消）：把攒着的正文余量冲出去，气泡尾部不丢字。
        if !content_buf.is_empty() {
            on_delta(&content_buf);
        }
        Ok((
            crate::llm::ChatResponse {
                content: outcome.content,
                tool_calls: Vec::new(),
                prompt_tokens: (outcome.prompt_tokens > 0).then_some(outcome.prompt_tokens),
                completion_tokens: (outcome.completion_tokens > 0)
                    .then_some(outcome.completion_tokens),
            },
            outcome.exhausted,
        ))
    }

    /// 标记中断：流读取循环会在下一个增量处停下，并保留已生成内容。
    pub fn cancel_generation(&self, generation_id: &str) {        let registry = self
            .cancellations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(token) = registry.get(generation_id) {
            token.store(true, Ordering::Relaxed);
            tracing::info!(run_id = %generation_id, "取消标记已置位");
        } else {
            // 找不到令牌 = 生成已结束（或从未注册）。前端还停在运行中时，
            // 这条日志能直接指向「后端已收尾、前端 Promise 未返回」类卡死。
            tracing::warn!(
                run_id = %generation_id,
                "取消请求找不到运行中的令牌（生成可能已结束或从未开始）"
            );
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
            action: request.action.clone().unwrap_or_else(|| "chat".to_string()),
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

// ---------- 改写提交卡 ----------

/// 卡片工具名 → 卡片类型（续写 / 改写 / 分段）。
const CARD_TOOLS: &[(&str, &str)] = &[
    ("rewrite_text", "rewrite"),
    ("continue_writing", "continue"),
    ("plan_segments", "segment"),
    ("write_segment", "segment"),
];

/// 偷懒模式单段正文的硬上限：终卡超限即截断并在卡上标记 isTruncated。
const SEGMENT_MAX_CHARS: usize = 500;

/// react 循环的轮次上限：讨论模式改写卡的真实需求都在个位数轮，
/// 上限只兜模型病态循环（慢模型一轮可达数分钟，宽上限等于无限转圈）。
const MAX_TOOL_STEPS: usize = 16;

/// 生成动作是否属于写作三档（daily / lazy / auto）。
fn is_writing_action(action: Option<&str>) -> bool {
    matches!(action, Some("daily" | "lazy" | "auto"))
}

fn card_tool_kind(name: &str) -> Option<&'static str> {
    CARD_TOOLS
        .iter()
        .find(|(tool, _)| *tool == name)
        .map(|(_, kind)| *kind)
}

/// 卡片工具 → 过程行标签。
fn card_step_label(tool: &str) -> &'static str {
    match tool {
        "continue_writing" => "续写卡",
        "plan_segments" => "分段清单",
        "write_segment" => "写段",
        _ => "改写卡",
    }
}

/// 按字符数截断；返回（截断后的文本，是否发生了截断）。
fn clamp_chars(text: &str, max_chars: usize) -> (String, bool) {
    if text.chars().count() <= max_chars {
        return (text.to_string(), false);
    }
    (text.chars().take(max_chars).collect(), true)
}

/// 空的 segment 卡骨架（kind = segment，session 待填）。
fn new_segment_card(session_id: Option<String>) -> GenerationCard {
    GenerationCard {
        kind: "segment".to_string(),
        text: String::new(),
        anchor: None,
        start_line: None,
        end_line: None,
        whole_chapter: false,
        session_id,
        segment_index: None,
        plan: None,
        is_truncated: None,
    }
}

/// 解析分段清单数组：index 必有、goal 非空的项才算有效，脏数据直接丢弃。
fn parse_plan_items(value: &serde_json::Value) -> Vec<SegmentPlanItem> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let index = item.get("index").and_then(serde_json::Value::as_u64)? as u32;
                    let goal = item
                        .get("goal")
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|goal| !goal.is_empty())?
                        .to_string();
                    let is_closing = item
                        .get("isClosing")
                        .or_else(|| item.get("is_closing"))
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    Some(SegmentPlanItem {
                        index,
                        goal,
                        is_closing,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 从分段工具的终卡入参解析合并卡载荷：plan_segments 给清单；
/// write_segment 给段序号 + 正文（超 500 字截断标记）+ 可选的调整后清单。
fn parse_segment_card(tool: &str, input: &str, request: &GenerationRequest) -> GenerationCard {
    let session_id = request
        .segment_session
        .as_ref()
        .and_then(|session| session.session_id.clone());
    let mut card = new_segment_card(session_id);
    let Ok(value) = serde_json::from_str::<serde_json::Value>(input.trim()) else {
        return card;
    };
    if tool == "plan_segments" {
        let plan = parse_plan_items(value.get("segments").unwrap_or(&serde_json::Value::Null));
        if !plan.is_empty() {
            card.plan = Some(plan);
        }
        return card;
    }
    // write_segment。
    card.segment_index = Some(value["index"].as_u64().unwrap_or(0) as u32);
    let text = value["text"].as_str().unwrap_or("");
    let (clamped, truncated) = clamp_chars(text, SEGMENT_MAX_CHARS);
    card.text = clamped;
    card.is_truncated = truncated.then_some(true);
    let updated = value
        .get("updatedPlan")
        .or_else(|| value.get("updated_plan"))
        .filter(|plan| plan.is_array());
    if let Some(plan) = updated {
        let items = parse_plan_items(plan);
        if !items.is_empty() {
            card.plan = Some(items);
        }
    }
    card
}

/// 从流式半截入参 JSON 里增量抽取整数字段（如 write_segment 的 index）。
fn extract_partial_number(json: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\"");
    let key_pos = json.find(&needle)?;
    let rest = &json[key_pos + needle.len()..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// 偷懒模式本轮的分段上下文三块：清单（带完成标记）、待入稿片段、本段目标。
/// 放在【正文最近内容】之后、【任务】之前（见 render_user）。
fn segment_context_blocks(session: &SegmentSessionState) -> String {
    if session.plan.is_empty() {
        return String::new();
    }
    let written =
        |index: u32| session.segments.iter().any(|segment| segment.index == index);
    let mut blocks = String::from("【本章分段清单】\n");
    for item in &session.plan {
        let status = if written(item.index) {
            "已写出"
        } else if session.write_index == Some(item.index) {
            "本轮要写"
        } else {
            "待写"
        };
        let closing = if item.is_closing { "（收尾段）" } else { "" };
        blocks.push_str(&format!(
            "{}. {}{}【{}】\n",
            item.index, item.goal, closing, status
        ));
    }
    if !session.segments.is_empty() {
        blocks.push_str("【待入稿片段】（已写出、作者尚未插入正文的段落，按序）\n");
        for segment in &session.segments {
            blocks.push_str(&format!("（第 {} 段）{}\n\n", segment.index, segment.text));
        }
    }
    if let Some(index) = session.write_index {
        if let Some(item) = session.plan.iter().find(|item| item.index == index) {
            blocks.push_str(&format!("【本段目标】第 {} 段：{}\n", index, item.goal));
        }
    }
    blocks
}

/// 改写「提交卡」工具：不在服务端落正文，只把正文交给前端卡片，
/// 由作者确认后再进稿件。回执引导模型不要复述正文。
struct CardTool {
    name: &'static str,
    description: &'static str,
}

impl AgentTool for CardTool {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        self.description
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "anchor": {"type": "string", "description": "正文中被替换的原文片段（文本定位）"},
                "start_line": {"type": "integer", "description": "被替换范围的起始行号（含，从 1 计，口径与 grep_text 一致）；与 anchor 二选一"},
                "end_line": {"type": "integer", "description": "被替换范围的结束行号（含），缺省同 start_line"},
                "whole_chapter": {"type": "boolean", "description": "整章替换时为 true，text 给整章新正文；与 anchor / start_line 互斥"},
                "text": {"type": "string", "description": "改写后的完整正文"}
            },
            "required": ["text"]
        })
    }

    fn call(&self, _input: &str) -> AppResult<String> {
        Ok("卡片已展示给作者，本轮完成。不要重复提交，也不要在回答里复述这段正文。"
            .to_string())
    }

    /// 提交卡是 final 工具：执行成功即结束本轮 react 循环，一次只出一张卡。
    fn is_final(&self) -> bool {
        true
    }
}

/// 讨论模式的固定工具装配：改写卡 + 全部只读检索工具 + 正文检索与读取。
/// 正文工具以本章实时草稿为准，chapter 参数可查其他章。
pub fn assemble_discussion_tools(
    store: Arc<Store>,
    chapter_content: &str,
    book_id: &str,
    chapter_no: usize,
) -> Vec<Box<dyn AgentTool>> {
    let mut tools: Vec<Box<dyn AgentTool>> = vec![Box::new(CardTool {
        name: "rewrite_text",
        description: "改写正文：作者引用了一段正文并要求润色、改写、换风格或调整这段文字时调用；\
定位方式三选一：anchor 给被替换的原文片段，或 start_line/end_line 按行定位（口径与 grep_text 一致），\
整章替换用 whole_chapter=true 且 text 给整章新正文。\
一轮只调用一次，提交即本轮完成。",
    })];
    tools.extend(assemble_research_tools(store, book_id, chapter_no, chapter_content));
    tools
}

/// 日常模式的工具装配：续写卡 + 改写卡 + 只读检索（设定集可读、不能出设定卡）+
/// 正文检索与读取。与全能模式的差别只在去掉了设定提案工具。
pub fn assemble_daily_tools(
    store: Arc<Store>,
    chapter_content: &str,
    book_id: &str,
    chapter_no: usize,
) -> Vec<Box<dyn AgentTool>> {
    let mut tools: Vec<Box<dyn AgentTool>> = vec![
        Box::new(CardTool {
            name: "continue_writing",
            description: "续写正文片段：按作者要求接着正文末尾往下写时调用，单次生成的正文不得超过 500 字。\
修改、替换已有文字不要用本工具，用 rewrite_text。一轮只调用一次，提交即本轮完成。",
        }),
    ];
    tools.extend(assemble_discussion_tools(store, chapter_content, book_id, chapter_no));
    tools
}

/// 写作模式的工具装配（原「全能」模式）：续写卡 + 改写卡 + 设定提案 +
/// 全套只读检索 + 正文检索与读取。全能档使用这一份清单。
pub fn assemble_writing_tools(
    store: Arc<Store>,
    chapter_content: &str,
    book_id: &str,
    chapter_no: usize,
) -> Vec<Box<dyn AgentTool>> {
    let mut tools: Vec<Box<dyn AgentTool>> = vec![
        Box::new(CardTool {
            name: "continue_writing",
            description: "续写正文：作者想让你接着正文末尾往下写新内容时调用。\
修改、替换已有文字（改写/重写/年轻化等）不要用本工具，用 rewrite_text。\
一轮只调用一次，提交即本轮完成。",
        }),
        Box::new(CardTool {
            name: "rewrite_text",
            description: "改写正文：作者想修改、替换或重写已有文字（年轻化、换风格、调整某段、整章重写等）时调用；\
定位方式三选一：anchor 给被替换的原文片段，或 start_line/end_line 按行定位（口径与 grep_text 一致），\
整章替换用 whole_chapter=true 且 text 给整章新正文。\
一轮只调用一次，提交即本轮完成。",
        }),
    ];
    tools.extend(codex::codex_agent_tools(Arc::clone(&store), chapter_no));
    tools.extend(assemble_text_tools(store, book_id, chapter_no, chapter_content));
    tools
}

/// 偷懒模式的工具装配：排段 + 写段两个编排工具（替代续写卡）+ 改写卡 +
/// 只读检索（设定集可读、不能出设定提案）。每轮按请求带入的清单校验段序号。
pub fn assemble_lazy_tools(
    store: Arc<Store>,
    chapter_content: &str,
    book_id: &str,
    chapter_no: usize,
    session: &SegmentSessionState,
) -> Vec<Box<dyn AgentTool>> {
    let mut tools: Vec<Box<dyn AgentTool>> = vec![
        Box::new(PlanSegmentsTool),
        Box::new(WriteSegmentTool {
            plan: session.plan.clone(),
        }),
        Box::new(CardTool {
            name: "rewrite_text",
            description: "改写正文：作者要求修改、替换或重写已有文字（润色、换风格、调整某段、整章重写等）时调用；\
定位方式三选一：anchor 给被替换的原文片段，或 start_line/end_line 按行定位（口径与 grep_text 一致），\
整章替换用 whole_chapter=true 且 text 给整章新正文。\
一轮只调用一次，提交即本轮完成。",
        }),
    ];
    tools.extend(assemble_research_tools(store, book_id, chapter_no, chapter_content));
    tools
}

/// 偷懒模式·排段工具：提交整章分段清单，提交即本轮结束（final 工具）。
struct PlanSegmentsTool;

impl AgentTool for PlanSegmentsTool {
    fn name(&self) -> &str {
        "plan_segments"
    }

    fn description(&self) -> &str {
        "提交本章正文的分段清单：把整章拆成 3～8 段（每段不超过 500 字），\
按写作顺序给出每段的目标，最后一段 isClosing=true（收尾段）。\
提交后本轮结束，逐段写作由后续轮次推进。"
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "segments": {
                    "type": "array",
                    "description": "分段清单，按写作顺序排列",
                    "items": {
                        "type": "object",
                        "properties": {
                            "index": {"type": "integer", "description": "段序号，从 1 开始连续编号"},
                            "goal": {"type": "string", "description": "这一段要写什么（一句话目标）"},
                            "isClosing": {"type": "boolean", "description": "最后一段（收尾段）为 true，其余省略"}
                        },
                        "required": ["index", "goal"]
                    }
                }
            },
            "required": ["segments"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = serde_json::from_str::<serde_json::Value>(input.trim())
            .map_err(|_| AppError::Validation("工具入参需要是 JSON 对象".to_string()))?;
        let items = parse_plan_items(value.get("segments").unwrap_or(&serde_json::Value::Null));
        if items.is_empty() {
            return Err(AppError::Validation(
                "分段清单不能为空：给出每段的 index 与 goal".to_string(),
            ));
        }
        Ok("分段清单已展示给作者，本轮结束。不要在本轮继续调用 write_segment。".to_string())
    }

    fn is_final(&self) -> bool {
        true
    }
}

/// 偷懒模式·写段工具：写出清单中的一段正文（≤500 字），一段一轮（final 工具）。
struct WriteSegmentTool {
    /// 本轮请求带入的清单：校验 index 存在，不存在时报错让模型对照自纠。
    plan: Vec<SegmentPlanItem>,
}

impl AgentTool for WriteSegmentTool {
    fn name(&self) -> &str {
        "write_segment"
    }

    fn description(&self) -> &str {
        "写出分段清单中的一段正文（不超过 500 字）：只写【本段目标】指的这一段，\
衔接【待入稿片段】往下推进，不重复已有段落；\
需要调整后续分段时在 updatedPlan 里给出调整后的完整清单。一轮只调用一次。"
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "index": {"type": "integer", "description": "要写的段序号（与【本段目标】一致）"},
                "text": {"type": "string", "description": "本段正文，不超过 500 字"},
                "updatedPlan": {
                    "type": "array",
                    "description": "可选：情节需要调整时给出调整后的完整分段清单，结构与 plan_segments 的 segments 相同",
                    "items": {
                        "type": "object",
                        "properties": {
                            "index": {"type": "integer"},
                            "goal": {"type": "string"},
                            "isClosing": {"type": "boolean"}
                        },
                        "required": ["index", "goal"]
                    }
                }
            },
            "required": ["index", "text"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = serde_json::from_str::<serde_json::Value>(input.trim())
            .map_err(|_| AppError::Validation("工具入参需要是 JSON 对象".to_string()))?;
        let index = value
            .get("index")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| AppError::Validation("缺少 index（段序号）".to_string()))?
            as u32;
        if !self.plan.iter().any(|item| item.index == index) {
            return Err(AppError::Validation(format!(
                "分段清单里没有第 {index} 段：对照【本章分段清单】核对段序号后重试"
            )));
        }
        let text = value
            .get("text")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| AppError::Validation(format!("第 {index} 段缺少正文 text")))?;
        let _ = text;
        Ok("本段正文已展示给作者，本轮完成。等待下一轮再写下一段。".to_string())
    }

    fn is_final(&self) -> bool {
        true
    }
}

/// 只读检索工具装配（不含改写卡）：设定集检索 + 正文检索与读取。
pub(crate) fn assemble_research_tools(
    store: Arc<Store>,
    book_id: &str,
    chapter_no: usize,
    chapter_content: &str,
) -> Vec<Box<dyn AgentTool>> {
    let mut tools = codex::codex_read_tools(Arc::clone(&store), chapter_no);
    tools.extend(assemble_text_tools(store, book_id, chapter_no, chapter_content));
    tools
}

/// 正文检索与读取工具：写作模式的提案工具集已含设定集检索，单独取这一组避免重复装配。
fn assemble_text_tools(
    store: Arc<Store>,
    book_id: &str,
    chapter_no: usize,
    chapter_content: &str,
) -> Vec<Box<dyn AgentTool>> {
    vec![
        Box::new(GrepChapterTool {
            store: Arc::clone(&store),
            book_id: book_id.to_string(),
            chapter_no,
            content: chapter_content.to_string(),
        }),
        Box::new(ReadChapterTool {
            store,
            book_id: book_id.to_string(),
            chapter_no,
            content: chapter_content.to_string(),
        }),
    ]
}

/// 码字的正文检索工具：按关键词搜正文，返回匹配行及前后文（带行号）。
/// 行号与作者引用块（第x章 第x行）同一口径：正文按换行拆行、从 1 计，
/// 模型可用引用文本里的词句反查引用位置的前后文。
/// 缺省搜当前章实时草稿，chapter 参数可搜其他章节的落库正文。
struct GrepChapterTool {
    store: Arc<Store>,
    book_id: String,
    /// 当前章号（order_index + 1，从 1 计），chapter 缺省或等于它时用实时草稿。
    chapter_no: usize,
    /// 前端实时传来的本章正文（未落库的草稿也以它为准）。
    content: String,
}

#[cfg(test)]
mod tool_assembly_tests {
    use super::*;

    /// 讨论模式装配新清单：改写卡 + 只读检索 + 正文工具，任何提案类工具都不出现。
    #[test]
    fn discussion_mode_assembles_fixed_toolset() {
        let store = Arc::new(Store::open_in_memory().expect("内存库初始化"));
        let tools = assemble_discussion_tools(store, "", "b1", 1);
        let names: Vec<&str> = tools.iter().map(|tool| tool.name()).collect();
        for expected in [
            "rewrite_text",
            "search_facts",
            "get_entity",
            "get_thread",
            "list_threads",
            "get_timeline",
            "who_knows",
            "grep_text",
            "read_text",
        ] {
            assert!(names.contains(&expected), "讨论模式应装配 {expected}");
        }
        for forbidden in [
            "continue_writing",
            "propose_codex",
            "edit_codex",
            "delete_codex",
        ] {
            assert!(
                !names.contains(&forbidden),
                "讨论模式不应装配 {forbidden}"
            );
        }
    }

    /// 偷懒模式装配新清单：排段 + 写段 + 改写卡 + 只读检索，无续写卡与提案工具。
    #[test]
    fn lazy_mode_assembles_segment_toolset() {
        let store = Arc::new(Store::open_in_memory().expect("内存库初始化"));
        let session = SegmentSessionState {
            session_id: Some("s1".to_string()),
            plan: vec![SegmentPlanItem {
                index: 1,
                goal: "开场".to_string(),
                is_closing: false,
            }],
            segments: vec![],
            write_index: Some(1),
        };
        let tools = assemble_lazy_tools(store, "", "b1", 1, &session);
        let names: Vec<&str> = tools.iter().map(|tool| tool.name()).collect();
        for expected in [
            "plan_segments",
            "write_segment",
            "rewrite_text",
            "search_facts",
            "grep_text",
        ] {
            assert!(names.contains(&expected), "偷懒模式应装配 {expected}");
        }
        for forbidden in [
            "continue_writing",
            "propose_codex",
            "edit_codex",
            "delete_codex",
        ] {
            assert!(
                !names.contains(&forbidden),
                "偷懒模式不应装配 {forbidden}"
            );
        }
        // write_segment 的段序号按本轮清单校验：清单里没有的段直接拒绝让模型自纠。
        let error = AgentTool::call(&*tools[1], r#"{"index":9,"text":"正文"}"#).unwrap_err();
        assert_eq!(error.code(), "validation");
        let ok = AgentTool::call(&*tools[1], r#"{"index":1,"text":"正文"}"#)
            .expect("清单内的段应通过");
        assert!(ok.contains("本轮完成"));
    }
}

/// 每个匹配默认携带的上下文行数。
const GREP_DEFAULT_CONTEXT: usize = 2;
/// 单次返回的匹配数上限：关键词太泛时不把上下文窗口吃满。
const GREP_MAX_MATCHES: usize = 20;
/// 单行输出的长度上限。
const GREP_LINE_CHARS: usize = 80;

impl GrepChapterTool {
    /// 解析 chapter 参数对应的正文：缺省或等于当前章用实时草稿，
    /// 其他章查落库内容，查不到给出明确提示。
    fn content_for(&self, chapter: Option<u64>) -> String {
        let requested = chapter.map(|value| value as usize);
        if requested.is_none() || requested == Some(self.chapter_no) {
            return self.content.clone();
        }
        let no = requested.unwrap() as i64;
        let found = self.store.with_conn(|conn| {
            crate::store::chapter::find_by_order(conn, &self.book_id, no - 1)
        });
        match found {
            Ok(Some(record)) if !record.content.trim().is_empty() => record.content,
            Ok(_) => String::new(),
            Err(_) => String::new(),
        }
    }

    fn run(&self, content: &str, query: &str, context: usize) -> String {
        if content.trim().is_empty() {
            return "（该章还没有正文）".to_string();
        }
        let query = query.to_lowercase();
        let lines: Vec<&str> = content.split('\n').collect();
        let mut out = String::new();
        let mut shown = 0usize;
        for (index, line) in lines.iter().enumerate() {
            if shown >= GREP_MAX_MATCHES {
                out.push_str(&format!("（匹配过多，仅显示前 {GREP_MAX_MATCHES} 处）\n"));
                break;
            }
            if !line.to_lowercase().contains(&query) {
                continue;
            }
            shown += 1;
            let start = index.saturating_sub(context);
            let end = (index + context + 1).min(lines.len());
            out.push_str(&format!("── 第 {} 行 ──\n", index + 1));
            for row in start..end {
                let text = crate::agent::clip_chars(lines[row].trim(), GREP_LINE_CHARS);
                let marker = if row == index { '>' } else { ' ' };
                out.push_str(&format!("{marker}{}|{text}\n", row + 1));
            }
        }
        if shown == 0 {
            return "没有匹配的行。换个更独特的词句再试。".to_string();
        }
        format!("共 {shown} 处匹配（行号与引用块同一口径）：\n{out}")
    }
}

impl AgentTool for GrepChapterTool {
    fn name(&self) -> &str {
        "grep_text"
    }

    fn description(&self) -> &str {
        "按关键词搜索正文，返回匹配行及前后文（带行号，行号与作者引用块里的行号同一口径）。\
缺省搜当前章（实时草稿）；要查其他章节传 chapter（章号，从 1 计）。\
查看作者引用片段的前后文时，用引用文本里的词句作关键词搜索。"
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "搜索关键词，用正文里的原文词句"},
                "chapter": {"type": "integer", "description": "章号（从 1 计），缺省搜当前章"},
                "context": {"type": "integer", "description": "每个匹配前后各带的行数，默认 2，最大 10"}
            },
            "required": ["query"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = serde_json::from_str::<serde_json::Value>(input.trim())
            .map_err(|_| AppError::Validation("工具入参需要是 JSON 对象".to_string()))?;
        let query = value
            .get("query")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| AppError::Validation("缺少 query".to_string()))?;
        let chapter = value.get("chapter").and_then(serde_json::Value::as_u64);
        let context = value
            .get("context")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(GREP_DEFAULT_CONTEXT as u64)
            .clamp(0, 10) as usize;
        let content = self.content_for(chapter);
        if chapter.is_some() && content.is_empty() {
            return Ok(format!(
                "第 {} 章不存在或还没有正文。先确认章号，再用缺省 chapter 搜当前章。",
                chapter.unwrap()
            ));
        }
        Ok(self.run(&content, query, context))
    }
}

/// 码字的正文读取工具：按行号区间读正文片段。
/// 行号与 grep_text 及作者引用块同一口径，配合使用可先搜后读更大范围的前后文。
/// 缺省读当前章实时草稿，chapter 参数可读其他章节的落库正文。
struct ReadChapterTool {
    store: Arc<Store>,
    book_id: String,
    /// 当前章号（order_index + 1，从 1 计），chapter 缺省或等于它时用实时草稿。
    chapter_no: usize,
    /// 前端实时传来的本章正文（未落库的草稿也以它为准）。
    content: String,
}

/// 单次读取的行数上限：行号区间太宽时不把上下文窗口吃满。
const READ_MAX_LINES: usize = 100;
/// 单次读取输出的字符数上限。
const READ_MAX_CHARS: usize = 4_000;

impl ReadChapterTool {
    /// 解析 chapter 参数对应的正文：缺省或等于当前章用实时草稿，
    /// 其他章查落库内容，查不到给出明确提示。
    fn content_for(&self, chapter: Option<u64>) -> String {
        let requested = chapter.map(|value| value as usize);
        if requested.is_none() || requested == Some(self.chapter_no) {
            return self.content.clone();
        }
        let no = requested.unwrap() as i64;
        let found = self.store.with_conn(|conn| {
            crate::store::chapter::find_by_order(conn, &self.book_id, no - 1)
        });
        match found {
            Ok(Some(record)) if !record.content.trim().is_empty() => record.content,
            Ok(_) => String::new(),
            Err(_) => String::new(),
        }
    }

    fn run(&self, content: &str, start_line: usize, end_line: usize) -> String {
        if content.trim().is_empty() {
            return "（该章还没有正文）".to_string();
        }
        let lines: Vec<&str> = content.split('\n').collect();
        let total = lines.len();
        // 起止写反时自动对调；两端钳制进有效范围。
        let (start, end) = if start_line <= end_line {
            (start_line, end_line)
        } else {
            (end_line, start_line)
        };
        let start = start.max(1);
        let end = end.min(total);
        if start > end {
            return format!("行号超出范围：本章共 {total} 行。");
        }
        let mut out = format!("第 {start} 行 ～ 第 {end} 行（本章共 {total} 行）：\n");
        let rows_end = end.min(start - 1 + READ_MAX_LINES);
        let mut chars = 0usize;
        let mut truncated = false;
        for row in (start - 1)..rows_end {
            let text = lines[row].trim_end();
            let line = format!("{}|{text}\n", row + 1);
            if chars + line.chars().count() > READ_MAX_CHARS {
                truncated = true;
                break;
            }
            chars += line.chars().count();
            out.push_str(&line);
        }
        if truncated || rows_end < end {
            out.push_str("（内容过长已截断，可用更窄的行号区间继续读取）\n");
        }
        out
    }
}

impl AgentTool for ReadChapterTool {
    fn name(&self) -> &str {
        "read_text"
    }

    fn description(&self) -> &str {
        "按行号区间读取正文片段（行号与作者引用块及 grep_text 结果里的行号同一口径）。\
缺省读当前章（实时草稿）；要读其他章节传 chapter（章号，从 1 计）。\
先用 grep_text 搜索定位，再用本工具读更大范围的前后文。"
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "start_line": {"type": "integer", "description": "起始行号（含），从 1 计"},
                "end_line": {"type": "integer", "description": "结束行号（含），缺省只读起始行"},
                "chapter": {"type": "integer", "description": "章号（从 1 计），缺省读当前章"}
            },
            "required": ["start_line"]
        })
    }

    fn call(&self, input: &str) -> AppResult<String> {
        let value = serde_json::from_str::<serde_json::Value>(input.trim())
            .map_err(|_| AppError::Validation("工具入参需要是 JSON 对象".to_string()))?;
        let start_line = value
            .get("start_line")
            .and_then(serde_json::Value::as_u64)
            .filter(|line| *line >= 1)
            .ok_or_else(|| AppError::Validation("缺少 start_line".to_string()))?
            as usize;
        let end_line = value
            .get("end_line")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(start_line as u64) as usize;
        let chapter = value.get("chapter").and_then(serde_json::Value::as_u64);
        let content = self.content_for(chapter);
        if chapter.is_some() && content.is_empty() {
            return Ok(format!(
                "第 {} 章不存在或还没有正文。先确认章号，再用缺省 chapter 读当前章。",
                chapter.unwrap()
            ));
        }
        Ok(self.run(&content, start_line, end_line))
    }
}

/// 提交卡工具入参：text 必带；定位参数仅 rewrite_text 语义有效
/// （anchor 文本匹配 / start_line+end_line 行号定位 / whole_chapter 整章替换）。
struct CardInput {
    text: String,
    anchor: Option<String>,
    start_line: Option<u64>,
    end_line: Option<u64>,
    whole_chapter: bool,
}

fn parse_card_input(tool: &str, input: &str) -> CardInput {
    let fallback = || CardInput {
        text: input.trim().to_string(),
        anchor: None,
        start_line: None,
        end_line: None,
        whole_chapter: false,
    };
    serde_json::from_str::<serde_json::Value>(input.trim())
        .ok()
        .and_then(|value| {
            value["text"].as_str().map(|text| {
                let rewrite = tool == "rewrite_text";
                CardInput {
                    text: text.to_string(),
                    anchor: rewrite
                        .then(|| value["anchor"].as_str().map(str::to_string))
                        .flatten(),
                    start_line: rewrite.then(|| value["start_line"].as_u64()).flatten(),
                    end_line: rewrite.then(|| value["end_line"].as_u64()).flatten(),
                    whole_chapter: rewrite && value["whole_chapter"].as_bool().unwrap_or(false),
                }
            })
        })
        .unwrap_or_else(fallback)
}

/// 从流式到达的半截工具入参 JSON 里增量抽取字符串字段的已解码内容。
/// 只用于卡片正文的流式预览：首个 `"key"` 匹配处起读（正文值在入参 JSON 里
/// 通常靠前，内容中再出现同名字面量的概率可忽略），完整入参仍以轮末
/// ToolCall 的 JSON 为准。
fn extract_partial_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let key_pos = json.find(&needle)?;
    let rest = &json[key_pos + needle.len()..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                // \uXXXX：不足 4 位十六进制（截断）时丢弃残段，等下一段补全。
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    if hex.len() == 4 {
                        if let Some(c) = u32::from_str_radix(&hex, 16)
                            .ok()
                            .and_then(char::from_u32)
                        {
                            out.push(c);
                        }
                    }
                }
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    // 没有闭合引号：字符串还在生成中，返回已解码部分。
    Some(out)
}

/// 把工具调用转成前端状态行标签：动词 + 入参里的关键名字。
pub(crate) fn tool_step_label(name: &str, input: &str) -> String {
    const VERBS: &[(&str, &str)] = &[
        ("search_facts", "查设定"),
        ("get_entity", "查看实体"),
        ("get_thread", "查剧情线"),
        ("list_threads", "列剧情线"),
        ("get_timeline", "查时间线"),
        ("who_knows", "查知情"),
        ("propose_codex", "提交提案"),
        ("grep_text", "查正文"),
        ("read_text", "读正文"),
    ];
    let verb = VERBS
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, label)| *label)
        .unwrap_or(name);
    let detail = serde_json::from_str::<serde_json::Value>(input)
        .ok()
        .and_then(|value| {
            ["name", "entity_name", "query", "title", "chapter"]
                .iter()
                .find_map(|key| value.get(*key))
                .map(|item| {
                    if let Some(text) = item.as_str() {
                        text.to_string()
                    } else {
                        item.to_string()
                    }
                })
        })
        .map(|text| crate::agent::clip_chars(&text, 24));
    match detail {
        Some(detail) => format!("{verb}：{detail}"),
        None => verb.to_string(),
    }
}

fn to_provider_dto(record: &provider::ProviderRecord) -> ProviderDto {    ProviderDto {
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

fn to_draft_dto(record: draft::DraftRecord) -> DraftDto {
    DraftDto {
        id: record.id,
        book_id: record.book_id,
        title: record.title,
        content: record.content,
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}

/// 与原型一致的口径：去掉所有空白字符后的字符数。
fn count_words(text: &str) -> i64 {
    text.chars().filter(|c| !c.is_whitespace()).count() as i64
}

#[cfg(test)]
mod partial_string_tests {
    use super::extract_partial_string;
    #[test]
    fn extracts_closed_and_partial_strings() {
        // 完整 JSON：闭合引号截断。
        assert_eq!(
            extract_partial_string(r#"{"text":"雨夜","anchor":"雨"}"#, "text"),
            Some("雨夜".to_string())
        );
        // 半截 JSON：返回已解码部分。
        assert_eq!(
            extract_partial_string(r#"{"text":"雨夜里的灯"#, "text"),
            Some("雨夜里的灯".to_string())
        );
        // 转义与未闭合转义：解码已完整部分，残段丢弃。
        assert_eq!(
            extract_partial_string(r#"{"text":"他说\"好\"\n然后"#, "text"),
            Some("他说\"好\"\n然后".to_string())
        );
        assert_eq!(
            extract_partial_string(r#"{"text":"雨夜\u4e2d在灯下"#, "text"),
            Some("雨夜中在灯下".to_string())
        );
        // \u 残段在结尾：丢弃，等下一段累计补全。
        assert_eq!(
            extract_partial_string(r#"{"text":"雨夜\u4e"#, "text"),
            Some("雨夜".to_string())
        );
        // 键不存在或值非字符串：None。
        assert_eq!(extract_partial_string(r#"{"anchor":"雨"}"#, "text"), None);
        assert_eq!(extract_partial_string(r#"{"text":123"#, "text"), None);
    }
}

#[cfg(test)]
mod slot_resolution_tests {
    use super::*;
    use crate::llm::secrets::MemorySecretStore;
    use crate::store::Store;

    fn ctx_with_models() -> (AppContext, String, String, String) {
        let store = Store::open_in_memory().expect("内存库");
        let ctx = AppContext::from_parts(
            store,
            Arc::new(MemorySecretStore::default()) as Arc<dyn SecretStore>,
            std::env::temp_dir(),
        );
        let now = now_iso();
        let provider = provider::ProviderRecord {
            id: "p1".to_string(),
            name: "测试供应商".to_string(),
            kind: "ollama".to_string(),
            base_url: "http://127.0.0.1:11434".to_string(),
            api_key_ref: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        ctx.store
            .with_conn(|conn| provider::insert(conn, &provider))
            .expect("建供应商");
        let make_model = |id: &str, name: &str, is_default: bool| model::ModelRecord {
            id: id.to_string(),
            provider_id: provider.id.clone(),
            name: name.to_string(),
            display_name: name.to_string(),
            context_window: 32_000,
            temperature: 0.7,
            is_default,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        let discuss_model = make_model("m-discuss", "discuss-model", true);
        let write_model = make_model("m-write", "write-model", false);
        ctx.store
            .with_conn(|conn| {
                model::insert(conn, &discuss_model)?;
                model::insert(conn, &write_model)
            })
            .expect("建模型");
        (ctx, provider.id, discuss_model.id, write_model.id)
    }

    #[test]
    fn slot_default_beats_global_default() {
        let (ctx, _, discuss_id, write_id) = ctx_with_models();
        ctx.set_model_preference(ModelSlot::Write, Some(write_id.clone()))
            .expect("配置码字默认模型");
        // 讨论未配置 → 全局默认；码字已配置 → 槽位默认。
        let (_, discuss_model) = ctx
            .resolve_model_for_slot(ModelSlot::Discuss, None)
            .expect("解析讨论模型");
        assert_eq!(discuss_model.id, discuss_id);
        let (_, write_model) = ctx
            .resolve_model_for_slot(ModelSlot::Write, None)
            .expect("解析码字模型");
        assert_eq!(write_model.id, write_id);
    }

    #[test]
    fn deleted_slot_model_falls_back_to_global_default() {
        let (ctx, _, discuss_id, write_id) = ctx_with_models();
        ctx.set_model_preference(ModelSlot::Discuss, Some(write_id.clone()))
            .expect("配置讨论默认模型");
        ctx.delete_model(&write_id).expect("删除模型");
        let (_, resolved) = ctx
            .resolve_model_for_slot(ModelSlot::Discuss, None)
            .expect("降级解析");
        assert_eq!(resolved.id, discuss_id);
    }

    #[test]
    fn explicit_model_id_wins_over_slot() {
        let (ctx, _, _, write_id) = ctx_with_models();
        let (_, resolved) = ctx
            .resolve_model_for_slot(ModelSlot::Write, Some(&write_id))
            .expect("显式指定优先");
        assert_eq!(resolved.id, write_id);
    }

    #[test]
    fn set_preference_rejects_unknown_model_and_clears() {
        let (ctx, _, _, write_id) = ctx_with_models();
        let error = ctx
            .set_model_preference(ModelSlot::Write, Some("no-such-model".to_string()))
            .unwrap_err();
        assert_eq!(error.code(), "not_found");
        ctx.set_model_preference(ModelSlot::Write, Some(write_id))
            .expect("写入");
        assert_eq!(
            ctx.model_preferences().expect("读取").write.as_deref(),
            Some("m-write")
        );
        ctx.set_model_preference(ModelSlot::Write, None).expect("清除");
        assert_eq!(ctx.model_preferences().expect("读取").write, None);
    }
}

#[cfg(test)]
mod grep_text_tool_tests {
    use super::*;
    use crate::store::{book, chapter};

    fn call(tool: &GrepChapterTool, input: &str) -> String {
        AgentTool::call(tool, input).expect("grep 执行成功")
    }

    /// 内存库 + 一本书两章：第 1 章不落库（当前章用实时草稿），第 2 章落库供跨章搜索。
    fn store_with_chapters() -> Arc<Store> {
        let store = Arc::new(Store::open_in_memory().expect("内存库"));
        store
            .with_conn(|conn| {
                book::insert(
                    conn,
                    &book::BookRecord {
                        id: "b-1".to_string(),
                        title: "测试书".to_string(),
                        subtitle: None,
                        synopsis: None,
                        status: "active".to_string(),
                        created_at: "2026-01-01".to_string(),
                        updated_at: "2026-01-01".to_string(),
                    },
                )?;
                chapter::insert(
                    conn,
                    &chapter::ChapterRecord {
                        id: "c-2".to_string(),
                        book_id: "b-1".to_string(),
                        title: "第二章".to_string(),
                        order_index: 1,
                        content: "前章铺垫\n青铜钥匙出现在梦里\n后文呼应".to_string(),
                        word_count: 0,
                        status: "active".to_string(),
                        created_at: "2026-01-01".to_string(),
                        updated_at: "2026-01-01".to_string(),
                    },
                )
            })
            .expect("建库");
        store
    }

    fn tool(store: Arc<Store>) -> GrepChapterTool {
        GrepChapterTool {
            store,
            book_id: "b-1".to_string(),
            chapter_no: 1,
            content: "第一行开头\n青铜钥匙出现在梦里\n第三行铺垫\n钥匙又冷了一分\n第五行收尾"
                .to_string(),
        }
    }

    #[test]
    fn returns_matches_with_line_numbers_and_context() {
        let tool = tool(store_with_chapters());
        let out = call(&tool, r#"{"query":"钥匙"}"#);
        // 两处匹配，行号从 1 计，与引用块口径一致；匹配行带 > 标记。
        assert!(out.contains("共 2 处匹配"));
        assert!(out.contains("── 第 2 行 ──"));
        assert!(out.contains(">2|青铜钥匙出现在梦里"));
        assert!(out.contains("── 第 4 行 ──"));
        assert!(out.contains(">4|钥匙又冷了一分"));
        // 上下文行：第 2 行的匹配带出第 1、3 行，第 4 行带出第 3、5 行。
        assert!(out.contains(" 1|第一行开头"));
        assert!(out.contains(" 3|第三行铺垫"));
        assert!(out.contains(" 5|第五行收尾"));
    }

    #[test]
    fn no_match_and_empty_content_are_explained() {
        let tool = tool(store_with_chapters());
        assert!(call(&tool, r#"{"query":"不存在"}"#).contains("没有匹配的行"));
        let empty = GrepChapterTool {
            store: store_with_chapters(),
            book_id: "b-1".to_string(),
            chapter_no: 1,
            content: String::new(),
        };
        assert!(call(&empty, r#"{"query":"任意"}"#).contains("该章还没有正文"));
    }

    #[test]
    fn chapter_param_searches_other_chapters() {
        let tool = tool(store_with_chapters());
        // chapter=2 走落库正文，行号从该章重新计。
        let out = call(&tool, r#"{"query":"钥匙","chapter":2}"#);
        assert!(out.contains("共 1 处匹配"));
        assert!(out.contains(">2|青铜钥匙出现在梦里"));
        // 当前章号传 chapter 等价于缺省：仍用实时草稿。
        let out = call(&tool, r#"{"query":"钥匙","chapter":1}"#);
        assert!(out.contains(">2|青铜钥匙出现在梦里"));
        // 不存在的章给出明确提示。
        let out = call(&tool, r#"{"query":"钥匙","chapter":9}"#);
        assert!(out.contains("第 9 章不存在或还没有正文"));
    }

    #[test]
    fn missing_query_is_a_validation_error() {
        let tool = tool(store_with_chapters());
        let error = AgentTool::call(&tool, r#"{"context":3}"#).unwrap_err();
        assert_eq!(error.code(), "validation");
    }
}

#[cfg(test)]
mod read_text_tool_tests {
    use super::*;
    use crate::store::{book, chapter};

    fn call(tool: &ReadChapterTool, input: &str) -> String {
        AgentTool::call(tool, input).expect("read 执行成功")
    }

    /// 内存库 + 一本书两章：第 1 章不落库（当前章用实时草稿），第 2 章落库供跨章读取。
    fn store_with_chapters() -> Arc<Store> {
        let store = Arc::new(Store::open_in_memory().expect("内存库"));
        store
            .with_conn(|conn| {
                book::insert(
                    conn,
                    &book::BookRecord {
                        id: "b-1".to_string(),
                        title: "测试书".to_string(),
                        subtitle: None,
                        synopsis: None,
                        status: "active".to_string(),
                        created_at: "2026-01-01".to_string(),
                        updated_at: "2026-01-01".to_string(),
                    },
                )?;
                chapter::insert(
                    conn,
                    &chapter::ChapterRecord {
                        id: "c-2".to_string(),
                        book_id: "b-1".to_string(),
                        title: "第二章".to_string(),
                        order_index: 1,
                        content: "前章第一行\n前章第二行\n前章第三行".to_string(),
                        word_count: 0,
                        status: "active".to_string(),
                        created_at: "2026-01-01".to_string(),
                        updated_at: "2026-01-01".to_string(),
                    },
                )
            })
            .expect("建库");
        store
    }

    fn tool(store: Arc<Store>) -> ReadChapterTool {
        ReadChapterTool {
            store,
            book_id: "b-1".to_string(),
            chapter_no: 1,
            content: "一行\n二行\n三行\n四行".to_string(),
        }
    }

    #[test]
    fn reads_line_range_with_inclusive_endpoints() {
        let tool = tool(store_with_chapters());
        let out = call(&tool, r#"{"start_line":2,"end_line":3}"#);
        assert!(out.contains("第 2 行 ～ 第 3 行（本章共 4 行）"));
        assert!(out.contains("2|二行"));
        assert!(out.contains("3|三行"));
        assert!(!out.contains("1|一行"));
        assert!(!out.contains("4|四行"));
    }

    #[test]
    fn end_line_defaults_to_single_line_and_range_is_clamped() {
        let tool = tool(store_with_chapters());
        // 缺省 end_line 只读起始行。
        let out = call(&tool, r#"{"start_line":3}"#);
        assert!(out.contains("第 3 行 ～ 第 3 行"));
        assert!(out.contains("3|三行"));
        // 越界与写反都钳制回有效区间。
        let out = call(&tool, r#"{"start_line":2,"end_line":99}"#);
        assert!(out.contains("第 2 行 ～ 第 4 行"));
        let out = call(&tool, r#"{"start_line":3,"end_line":1}"#);
        assert!(out.contains("第 1 行 ～ 第 3 行"));
        // 起始行超出章节长度时给出说明。
        let out = call(&tool, r#"{"start_line":10}"#);
        assert!(out.contains("行号超出范围"));
        let empty = ReadChapterTool {
            store: store_with_chapters(),
            book_id: "b-1".to_string(),
            chapter_no: 1,
            content: String::new(),
        };
        assert!(call(&empty, r#"{"start_line":1}"#).contains("该章还没有正文"));
    }

    #[test]
    fn chapter_param_reads_other_chapters() {
        let tool = tool(store_with_chapters());
        // chapter=2 读落库的第二章。
        let out = call(&tool, r#"{"start_line":1,"end_line":3,"chapter":2}"#);
        assert!(out.contains("第 1 行 ～ 第 3 行（本章共 3 行）"));
        assert!(out.contains("1|前章第一行"));
        assert!(out.contains("3|前章第三行"));
        // 当前章号传 chapter 等价于缺省：仍用实时草稿。
        let out = call(&tool, r#"{"start_line":1,"chapter":1}"#);
        assert!(out.contains("1|一行"));
        // 不存在的章给出明确提示。
        let out = call(&tool, r#"{"start_line":1,"chapter":9}"#);
        assert!(out.contains("第 9 章不存在或还没有正文"));
    }

    #[test]
    fn overlong_reads_are_truncated_with_a_hint() {
        let content = (1..=150)
            .map(|row| format!("第{row}行的内容"))
            .collect::<Vec<_>>()
            .join("\n");
        let tool = ReadChapterTool {
            store: store_with_chapters(),
            book_id: "b-1".to_string(),
            chapter_no: 1,
            content,
        };
        let out = call(&tool, r#"{"start_line":1,"end_line":150}"#);
        assert!(out.contains("内容过长已截断"));
        // 行数上限（100 行）生效，提示作者用更窄区间继续读。
        assert!(out.contains("100|"));
        assert!(!out.contains("101|"));
    }

    #[test]
    fn missing_start_line_is_a_validation_error() {
        let tool = tool(store_with_chapters());
        let error = AgentTool::call(&tool, r#"{"end_line":2}"#).unwrap_err();
        assert_eq!(error.code(), "validation");
    }
}

#[cfg(test)]
mod segment_tools_tests {
    use super::*;
    use crate::shared::dto::{SegmentDraftItem, SegmentPlanItem};

    fn request(session: SegmentSessionState) -> GenerationRequest {
        GenerationRequest {
            model_id: None,
            book_id: "b1".to_string(),
            chapter_id: "c1".to_string(),
            prompt: String::new(),
            chapter_content: None,
            history: vec![],
            thinking_effort: None,
            action: Some("lazy".to_string()),
            segment_session: Some(session),
        }
    }

    fn session() -> SegmentSessionState {
        SegmentSessionState {
            session_id: Some("s1".to_string()),
            plan: vec![SegmentPlanItem {
                index: 1,
                goal: "开场".to_string(),
                is_closing: false,
            }],
            segments: vec![],
            write_index: Some(1),
        }
    }

    #[test]
    fn write_segment_card_truncates_at_500_chars() {
        let req = request(session());
        let long = "字".repeat(600);
        let input = format!(r#"{{"index":1,"text":"{long}"}}"#);
        let card = parse_segment_card("write_segment", &input, &req);
        assert_eq!(card.text.chars().count(), SEGMENT_MAX_CHARS);
        assert_eq!(card.is_truncated, Some(true));
        assert_eq!(card.segment_index, Some(1));
        assert_eq!(card.session_id.as_deref(), Some("s1"));
    }

    #[test]
    fn write_segment_card_carries_updated_plan() {
        let req = request(session());
        let input = r#"{"index":2,"text":"正文","updatedPlan":[{"index":2,"goal":"新目标","isClosing":true}]}"#;
        let card = parse_segment_card("write_segment", input, &req);
        let plan = card.plan.expect("应带调整后的清单");
        assert_eq!(plan.len(), 1);
        assert!(plan[0].is_closing);
        assert_eq!(card.is_truncated, None);
    }

    #[test]
    fn plan_segments_card_parses_valid_items_only() {
        let req = request(session());
        let input = r#"{"segments":[{"index":1,"goal":"开场"},{"index":2,"goal":"收尾","isClosing":true},{"index":3,"goal":""}]}"#;
        let card = parse_segment_card("plan_segments", input, &req);
        let plan = card.plan.expect("应带清单");
        assert_eq!(plan.len(), 2, "goal 为空的项被丢弃");
        assert!(plan[1].is_closing);
        assert!(card.text.is_empty());
    }

    #[test]
    fn segment_blocks_render_three_sections() {
        let state = SegmentSessionState {
            session_id: Some("s1".to_string()),
            plan: vec![
                SegmentPlanItem {
                    index: 1,
                    goal: "开场".to_string(),
                    is_closing: false,
                },
                SegmentPlanItem {
                    index: 2,
                    goal: "对峙".to_string(),
                    is_closing: false,
                },
                SegmentPlanItem {
                    index: 3,
                    goal: "收尾".to_string(),
                    is_closing: true,
                },
            ],
            segments: vec![SegmentDraftItem {
                index: 1,
                text: "第一段正文。".to_string(),
            }],
            write_index: Some(2),
        };
        let blocks = segment_context_blocks(&state);
        assert!(blocks.contains("【本章分段清单】"));
        assert!(blocks.contains("1. 开场【已写出】"));
        assert!(blocks.contains("2. 对峙【本轮要写】"));
        assert!(blocks.contains("3. 收尾（收尾段）【待写】"));
        assert!(blocks.contains("【待入稿片段】"));
        assert!(blocks.contains("（第 1 段）第一段正文。"));
        assert!(blocks.contains("【本段目标】第 2 段：对峙"));
    }

    #[test]
    fn empty_plan_renders_no_blocks() {
        assert!(segment_context_blocks(&SegmentSessionState::default()).is_empty());
    }

    #[test]
    fn extract_partial_number_reads_index() {
        assert_eq!(
            extract_partial_number(r#"{"index":3,"text":"雨"#, "index"),
            Some(3)
        );
        assert_eq!(extract_partial_number(r#"{"text":"雨"#, "index"), None);
    }
}
