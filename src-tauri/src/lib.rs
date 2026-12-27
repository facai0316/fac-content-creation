//! Tauri 外壳：只做 IPC 转发、事件广播和 app_data_dir 解析，业务逻辑全在 writers-core。

use std::sync::Arc;

use serde::Serialize;
use tauri::{Emitter, Manager, State};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use writers_core::commands::prose::ProseCommandOutcome;
use writers_core::commands::AppContext;
use writers_core::codex::BriefPreview;
use writers_core::shared::dto::*;
use writers_core::shared::error::AppError;
use writers_core::shared::events::{
    self, AgentStep, EntityChanged, GenerationChunk, ProseChunk, ProseStep, ProseUpdate,
};

/// 非阻塞日志写入的 WorkerGuard：必须保活到进程退出，否则日志丢失。
/// 字段本身不读，保活即用途。
#[allow(dead_code)]
struct LogGuard(tracing_appender::non_blocking::WorkerGuard);

/// 初始化日志：按天滚动写 `app_data_dir/logs/agent.log.*`，同时镜像到
/// stdout（`npm run tauri dev` 终端可见）。级别默认 info，可用 RUST_LOG 覆盖。
fn init_logging(data_dir: &std::path::Path) -> LogGuard {
    let log_dir = data_dir.join("logs");
    let _ = std::fs::create_dir_all(&log_dir);
    let (file_writer, guard) =
        tracing_appender::non_blocking(tracing_appender::rolling::daily(&log_dir, "agent.log"));
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(file_writer);
    let stdout_layer = tracing_subscriber::fmt::layer().with_ansi(true);
    tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stdout_layer)
        .init();
    LogGuard(guard)
}


struct AppState {
    ctx: Arc<AppContext>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    data_dir: String,
    db_path: String,
    platform: &'static str,
}

#[tauri::command]
fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        data_dir: state.ctx.data_dir().display().to_string(),
        db_path: state.ctx.db_path(),
        platform: std::env::consts::OS,
    }
}

#[tauri::command]
fn list_providers(state: State<'_, AppState>) -> Result<Vec<ProviderWithModels>, AppError> {
    state.ctx.providers_with_models()
}

#[tauri::command]
fn save_provider(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    input: ProviderInput,
) -> Result<ProviderDto, AppError> {
    let provider = state.ctx.save_provider(input)?;
    let _ = app.emit(
        events::PROVIDER_CHANGED,
        EntityChanged {
            id: provider.id.clone(),
        },
    );
    Ok(provider)
}

#[tauri::command]
fn delete_provider(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_provider(&id)?;
    let _ = app.emit(events::PROVIDER_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn save_model(state: State<'_, AppState>, input: ModelInput) -> Result<ModelDto, AppError> {
    state.ctx.save_model(input)
}

#[tauri::command]
fn delete_model(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.ctx.delete_model(&id)
}

#[tauri::command]
fn get_model_preferences(
    state: State<'_, AppState>,
) -> Result<ModelPreferencesDto, AppError> {
    state.ctx.model_preferences()
}

#[tauri::command]
fn set_model_preference(
    state: State<'_, AppState>,
    slot: ModelSlot,
    model_id: Option<String>,
) -> Result<(), AppError> {
    state.ctx.set_model_preference(slot, model_id)
}

#[tauri::command]
fn fetch_remote_models(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<Vec<RemoteModelDto>, AppError> {
    state.ctx.fetch_remote_models(&provider_id)
}

#[tauri::command]
fn list_books(state: State<'_, AppState>) -> Result<Vec<BookDto>, AppError> {
    state.ctx.books()
}

#[tauri::command]
fn create_book(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    input: BookInput,
) -> Result<BookDto, AppError> {
    let book = state.ctx.create_book(input)?;
    let _ = app.emit(
        events::BOOK_CREATED,
        EntityChanged {
            id: book.id.clone(),
        },
    );
    Ok(book)
}

#[tauri::command]
fn update_book(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    input: BookInput,
) -> Result<BookDto, AppError> {
    let book = state.ctx.update_book(&id, input)?;
    let _ = app.emit(
        events::BOOK_UPDATED,
        EntityChanged {
            id: book.id.clone(),
        },
    );
    Ok(book)
}

#[tauri::command]
fn delete_book(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_book(&id)?;
    let _ = app.emit(events::BOOK_DELETED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn list_chapters(state: State<'_, AppState>, book_id: String) -> Result<Vec<ChapterDto>, AppError> {
    state.ctx.chapters(&book_id)
}

#[tauri::command]
fn create_chapter(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    title: Option<String>,
) -> Result<ChapterDto, AppError> {
    let chapter = state.ctx.create_chapter(&book_id, title)?;
    let _ = app.emit(events::BOOK_UPDATED, EntityChanged { id: book_id });
    Ok(chapter)
}

#[tauri::command]
fn update_chapter(
    state: State<'_, AppState>,
    id: String,
    input: ChapterUpdate,
) -> Result<ChapterDto, AppError> {
    state.ctx.update_chapter(&id, input)
}

// ---------- 讨论草稿 ----------

#[tauri::command]
fn list_drafts(state: State<'_, AppState>, book_id: String) -> Result<Vec<DraftDto>, AppError> {
    state.ctx.drafts(&book_id)
}

#[tauri::command]
fn create_draft(state: State<'_, AppState>, book_id: String) -> Result<DraftDto, AppError> {
    state.ctx.create_draft(&book_id)
}

#[tauri::command]
fn update_draft(
    state: State<'_, AppState>,
    id: String,
    input: DraftUpdate,
) -> Result<DraftDto, AppError> {
    state.ctx.update_draft(&id, input)
}

#[tauri::command]
fn delete_draft(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.ctx.delete_draft(&id)
}

// ---------- 设定集 ----------

#[tauri::command]
fn list_codex_entities(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CodexEntityDto>, AppError> {
    state.ctx.codex_entities(&book_id)
}

#[tauri::command]
fn save_codex_entity(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexEntityInput,
) -> Result<CodexEntityDto, AppError> {
    let entity = state.ctx.save_codex_entity(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: entity.id.clone() });
    Ok(entity)
}

#[tauri::command]
fn delete_codex_entity(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_codex_entity(&id)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn list_codex_entries(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CodexEntryDto>, AppError> {
    state.ctx.codex_entries(&book_id)
}

#[tauri::command]
fn save_codex_entry(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexEntryInput,
) -> Result<CodexEntryDto, AppError> {
    let entry = state.ctx.save_codex_entry(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: entry.id.clone() });
    Ok(entry)
}

#[tauri::command]
fn delete_codex_entry(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_codex_entry(&id)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn list_codex_relations(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CodexRelationDto>, AppError> {
    state.ctx.codex_relations(&book_id)
}

#[tauri::command]
fn save_codex_relation(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexRelationInput,
) -> Result<CodexRelationDto, AppError> {
    let relation = state.ctx.save_codex_relation(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: relation.id.clone() });
    Ok(relation)
}

#[tauri::command]
fn delete_codex_relation(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_codex_relation(&id)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn list_codex_events(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CodexEventDto>, AppError> {
    state.ctx.codex_events(&book_id)
}

#[tauri::command]
fn save_codex_event(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexEventInput,
) -> Result<CodexEventDto, AppError> {
    let event = state.ctx.save_codex_event(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: event.id.clone() });
    Ok(event)
}

#[tauri::command]
fn delete_codex_event(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_codex_event(&id)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn list_codex_proposals(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CodexProposalDto>, AppError> {
    state.ctx.codex_proposals(&book_id)
}

#[tauri::command]
fn decide_codex_proposal(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    proposal_id: String,
    decision: CodexProposalDecision,
) -> Result<(), AppError> {
    state
        .ctx
        .decide_codex_proposal(&book_id, &proposal_id, decision)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: proposal_id });
    Ok(())
}

/// 设定提取：章节状态改为 final 后由前端触发。内部是一次阻塞的 LLM 调用，
/// 必须放到线程池——同步命令跑在主线程上，会把整个窗口卡住数秒（转圈、无响应）。
#[tauri::command]
async fn extract_codex(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
) -> Result<ExtractResultDto, AppError> {
    let ctx = Arc::clone(&state.ctx);
    let emitter = app;
    let emit_chapter_id = chapter_id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ctx.extract_codex(&book_id, &chapter_id)
    })
    .await
    .map_err(|error| AppError::Internal(format!("提取任务异常：{error}")))?;
    let _ = emitter.emit(events::CODEX_CHANGED, EntityChanged { id: emit_chapter_id });
    result
}

/// 设定提取：从草稿正文提取设定提案。内部是一次阻塞的 LLM 调用，
/// 必须放到线程池——同步命令跑在主线程上，会把整个窗口卡住数秒（转圈、无响应）。
#[tauri::command]
async fn extract_codex_draft(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    draft_id: String,
) -> Result<ExtractResultDto, AppError> {
    let ctx = Arc::clone(&state.ctx);
    let emitter = app;
    let emit_draft_id = draft_id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ctx.extract_codex_draft(&book_id, &draft_id)
    })
    .await
    .map_err(|error| AppError::Internal(format!("提取任务异常：{error}")))?;
    let _ = emitter.emit(events::CODEX_CHANGED, EntityChanged { id: emit_draft_id });
    result
}

/// 生成作战图：内部是一次阻塞的 LLM 调用，放到线程池执行。
#[tauri::command]
async fn generate_chapter_plan(
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
    intent: Option<String>,
) -> Result<CodexChapterPlanDto, AppError> {
    let ctx = Arc::clone(&state.ctx);
    tauri::async_runtime::spawn_blocking(move || {
        ctx.generate_chapter_plan(&book_id, &chapter_id, intent)
    })
    .await
    .map_err(|error| AppError::Internal(format!("作战图生成异常：{error}")))?
}

// ---------- 写作循环：收件箱与撤销（05） ----------

#[tauri::command]
fn codex_inbox(state: State<'_, AppState>, book_id: String) -> Result<Vec<CodexInboxGroupDto>, AppError> {
    state.ctx.codex_inbox(&book_id)
}

#[tauri::command]
fn undo_codex_ledger(state: State<'_, AppState>, entry_id: String) -> Result<(), AppError> {
    state.ctx.undo_codex_ledger(&entry_id)
}

#[tauri::command]
fn undo_codex_chapter(
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
) -> Result<usize, AppError> {
    state.ctx.undo_codex_chapter(&book_id, &chapter_id)
}

#[tauri::command]
fn keep_codex_chapter(
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
) -> Result<usize, AppError> {
    state.ctx.keep_codex_chapter(&book_id, &chapter_id)
}

#[tauri::command]
fn suppress_codex_proposal(
    state: State<'_, AppState>,
    book_id: String,
    proposal_id: String,
) -> Result<(), AppError> {
    state.ctx.suppress_codex_proposal(&book_id, &proposal_id)
}

#[tauri::command]
fn codex_preview(
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
    tail_text: String,
) -> Result<BriefPreview, AppError> {
    state.ctx.assemble_brief(&book_id, &chapter_id, &tail_text)
}

// ---------- 实测验证（0009）----------

#[tauri::command]
fn log_codex_maintenance(
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: Option<String>,
    surface: String,
    seconds: i64,
) -> Result<(), AppError> {
    state
        .ctx
        .codex_log_maintenance(&book_id, chapter_id.as_deref(), &surface, seconds)
}

#[tauri::command]
fn codex_metrics(state: State<'_, AppState>, book_id: String) -> Result<CodexMetricsDto, AppError> {
    state.ctx.codex_metrics(&book_id)
}

// ---------- 设定集账本（0007）----------

#[tauri::command]
fn codex_aliases(state: State<'_, AppState>, book_id: String) -> Result<Vec<CodexAliasDto>, AppError> {
    state.ctx.codex_aliases(&book_id)
}

#[tauri::command]
fn save_codex_alias(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexAliasInput,
) -> Result<CodexAliasDto, AppError> {
    let alias = state.ctx.save_codex_alias(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: alias.id.clone() });
    Ok(alias)
}

#[tauri::command]
fn delete_codex_alias(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_codex_alias(&id)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn codex_facts(state: State<'_, AppState>, book_id: String) -> Result<Vec<CodexFactDto>, AppError> {
    state.ctx.codex_facts(&book_id)
}

#[tauri::command]
fn save_codex_fact(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexFactInput,
) -> Result<CodexFactDto, AppError> {
    let fact = state.ctx.save_codex_fact(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: fact.id.clone() });
    Ok(fact)
}

#[tauri::command]
fn delete_codex_fact(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_codex_fact(&id)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn codex_states(state: State<'_, AppState>, book_id: String) -> Result<Vec<CodexStateDto>, AppError> {
    state.ctx.codex_states(&book_id)
}

#[tauri::command]
fn save_codex_state(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexStateInput,
) -> Result<CodexStateDto, AppError> {
    let state_record = state.ctx.save_codex_state(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: state_record.id.clone() });
    Ok(state_record)
}

#[tauri::command]
fn delete_codex_state(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_codex_state(&id)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn codex_threads(state: State<'_, AppState>, book_id: String) -> Result<Vec<CodexThreadDto>, AppError> {
    state.ctx.codex_threads(&book_id)
}

#[tauri::command]
fn save_codex_thread(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexThreadInput,
) -> Result<CodexThreadDto, AppError> {
    let thread = state.ctx.save_codex_thread(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: thread.id.clone() });
    Ok(thread)
}

#[tauri::command]
fn delete_codex_thread(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_codex_thread(&id)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn codex_timeline(state: State<'_, AppState>, book_id: String) -> Result<Vec<CodexTimelineDto>, AppError> {
    state.ctx.codex_timeline(&book_id)
}

#[tauri::command]
fn save_codex_timeline(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexTimelineInput,
) -> Result<CodexTimelineDto, AppError> {
    let timeline = state.ctx.save_codex_timeline(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: timeline.chapter_id.clone() });
    Ok(timeline)
}

#[tauri::command]
fn codex_knowledge(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CodexKnowledgeDto>, AppError> {
    state.ctx.codex_knowledge(&book_id)
}

#[tauri::command]
fn save_codex_knowledge(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexKnowledgeInput,
) -> Result<CodexKnowledgeDto, AppError> {
    let knowledge = state.ctx.save_codex_knowledge(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: knowledge.id.clone() });
    Ok(knowledge)
}

#[tauri::command]
fn delete_codex_knowledge(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_codex_knowledge(&id)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn codex_chapter_summary(
    state: State<'_, AppState>,
    chapter_id: String,
) -> Result<Option<CodexChapterSummaryDto>, AppError> {
    state.ctx.codex_chapter_summary(&chapter_id)
}

#[tauri::command]
fn codex_chapter_summaries(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CodexChapterSummaryDto>, AppError> {
    state.ctx.codex_chapter_summaries(&book_id)
}

#[tauri::command]
fn save_codex_chapter_summary(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexChapterSummaryInput,
) -> Result<CodexChapterSummaryDto, AppError> {
    let summary = state.ctx.save_codex_chapter_summary(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: summary.chapter_id.clone() });
    Ok(summary)
}

#[tauri::command]
fn codex_volume_plans(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CodexVolumePlanDto>, AppError> {
    state.ctx.codex_volume_plans(&book_id)
}

#[tauri::command]
fn save_codex_volume_plan(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexVolumePlanInput,
) -> Result<CodexVolumePlanDto, AppError> {
    let plan = state.ctx.save_codex_volume_plan(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: plan.id.clone() });
    Ok(plan)
}

#[tauri::command]
fn delete_codex_volume_plan(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_codex_volume_plan(&id)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn codex_chapter_plan(
    state: State<'_, AppState>,
    chapter_id: String,
) -> Result<Option<CodexChapterPlanDto>, AppError> {
    state.ctx.codex_chapter_plan(&chapter_id)
}

#[tauri::command]
fn save_codex_chapter_plan(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexChapterPlanInput,
) -> Result<CodexChapterPlanDto, AppError> {
    let plan = state.ctx.save_codex_chapter_plan(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: plan.chapter_id.clone() });
    Ok(plan)
}

#[tauri::command]
fn codex_style_profile(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Option<CodexStyleProfileDto>, AppError> {
    state.ctx.codex_style_profile(&book_id)
}

#[tauri::command]
fn save_codex_style_profile(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexStyleProfileInput,
) -> Result<CodexStyleProfileDto, AppError> {
    let profile = state.ctx.save_codex_style_profile(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: profile.book_id.clone() });
    Ok(profile)
}

#[tauri::command]
fn codex_style_samples(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CodexStyleSampleDto>, AppError> {
    state.ctx.codex_style_samples(&book_id)
}

#[tauri::command]
fn save_codex_style_sample(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    input: CodexStyleSampleInput,
) -> Result<CodexStyleSampleDto, AppError> {
    let sample = state.ctx.save_codex_style_sample(&book_id, input)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id: sample.id.clone() });
    Ok(sample)
}

#[tauri::command]
fn delete_codex_style_sample(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AppError> {
    state.ctx.delete_codex_style_sample(&id)?;
    let _ = app.emit(events::CODEX_CHANGED, EntityChanged { id });
    Ok(())
}

#[tauri::command]
fn codex_options(state: State<'_, AppState>, book_id: String) -> Result<CodexOptionsDto, AppError> {
    state.ctx.codex_options(&book_id)
}

#[tauri::command]
fn save_codex_options(
    state: State<'_, AppState>,
    book_id: String,
    input: CodexOptionsInput,
) -> Result<CodexOptionsDto, AppError> {
    state.ctx.save_codex_options(&book_id, input)
}

#[tauri::command]
fn codex_legacy_style_entries(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<CodexEntryDto>, AppError> {
    state.ctx.codex_legacy_style_entries(&book_id)
}

/// 流式生成：阻塞读取放在线程池里，正文增量走 `ai://chunk`，react 工具过程走 `ai://step`。
#[tauri::command]
async fn generate_stream(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    generation_id: String,
    request: GenerationRequest,
) -> Result<GenerationResult, AppError> {
    tracing::info!(
        run_id = %generation_id,
        "IPC 收到 generate_stream 请求"
    );
    let ctx = Arc::clone(&state.ctx);
    let emitter = app.clone();
    let step_emitter = app;
    let result_run_id = generation_id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let emit_handle = emitter.clone();
        let emit_id = generation_id.clone();
        // 命令层已经给 step 填了 generationId，直接转发即可。
        ctx.generate_stream(
            &emit_id,
            &request,
            &mut |delta| {
                if let Err(error) = emit_handle.emit(
                    events::AI_CHUNK,
                    GenerationChunk {
                        generation_id: emit_id.clone(),
                        delta: delta.to_string(),
                    },
                ) {
                    tracing::warn!(run_id = %emit_id, error = %error, "ai://chunk 事件发送失败");
                }
            },
            &mut |step: AgentStep| {
                if let Err(error) = step_emitter.emit(events::AI_STEP, step) {
                    tracing::warn!(run_id = %emit_id, error = %error, "ai://step 事件发送失败");
                }
            },
        )
    })
    .await
    .map_err(|error| AppError::Internal(format!("生成任务异常：{error}")))?;
    match &result {
        Ok(outcome) => tracing::info!(
            run_id = %result_run_id,
            cancelled = outcome.cancelled,
            exhausted = outcome.exhausted,
            content_chars = outcome.content.chars().count(),
            elapsed_ms = outcome.elapsed_ms,
            "generate_stream 任务返回终态"
        ),
        Err(error) => tracing::error!(
            run_id = %result_run_id,
            error = %error,
            "generate_stream 任务失败"
        ),
    }
    result
}

#[tauri::command]
fn cancel_generation(state: State<'_, AppState>, generation_id: String) {
    tracing::info!(run_id = %generation_id, "IPC 收到取消请求");
    state.ctx.cancel_generation(&generation_id);
}

#[tauri::command]
fn get_prose_run(state: State<'_, AppState>, run_id: String) -> Result<ProseRunDto, AppError> {
    state.ctx.get_prose_run(&run_id)
}

#[tauri::command]
fn list_prose_runs(
    state: State<'_, AppState>,
    chapter_id: String,
) -> Result<Vec<ProseRunDto>, AppError> {
    state.ctx.list_prose_runs(&chapter_id)
}

/// 取消运行：终态原样返回；否则改 Blocked 并广播状态事件。
#[tauri::command]
fn cancel_prose_run(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    run_id: String,
) -> Result<ProseRunDto, AppError> {
    tracing::info!(run_id = %run_id, "IPC 收到流水线取消请求");
    let run = state.ctx.cancel_prose_run(&run_id)?;
    let _ = app.emit(events::PROSE_UPDATE, ProseUpdate { run: run.clone(), chapter_content: None });
    Ok(run)
}

/// 广播一次状态变化（run 必带，chapter_content 仅在刚入稿时携带）。
fn emit_prose_update(app: &tauri::AppHandle, outcome: &ProseCommandOutcome) {
    let _ = app.emit(
        events::PROSE_UPDATE,
        ProseUpdate {
            run: outcome.run.clone(),
            chapter_content: outcome.chapter_content.clone(),
        },
    );
}

/// 启动一次运行：同步部分落库后立即返回，推进交给后台任务。
/// 必须是 async 命令并放进线程池：本章没卡时内部会补卡（一次阻塞的 LLM 调用），
/// 同步命令跑在主线程上，tokio::time::timeout 找不到运行时会直接 panic 打爆进程。
#[tauri::command]
async fn start_prose_run(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
    tier: Tier,
    sample: Option<String>,
    intent: Option<String>,
    chapter_content: Option<String>,
) -> Result<ProseCommandOutcome, AppError> {
    tracing::info!(chapter_id = %chapter_id, tier = ?tier, "IPC 收到流水线启动请求");
    let ctx = Arc::clone(&state.ctx);
    let run = tauri::async_runtime::spawn_blocking(move || {
        ctx.start_prose_run(
            &book_id,
            &chapter_id,
            tier,
            sample,
            intent,
            chapter_content,
        )
    })
    .await
    .map_err(|error| AppError::Internal(format!("启动任务异常：{error}")))??;
    let outcome = ProseCommandOutcome { run, chapter_content: None };
    emit_prose_update(&app, &outcome);
    spawn_prose_advance(app, Arc::clone(&state.ctx), outcome.run.id.clone());
    Ok(outcome)
}

/// 作战图面板确认当前卡。
#[tauri::command]
fn confirm_prose_card(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    run_id: String,
) -> Result<ProseCommandOutcome, AppError> {
    tracing::info!(run_id = %run_id, "IPC 收到作战卡确认请求");
    let outcome = state.ctx.confirm_prose_card(&run_id)?;
    emit_prose_update(&app, &outcome);
    spawn_prose_advance(app, Arc::clone(&state.ctx), outcome.run.id.clone());
    Ok(outcome)
}

/// 作者选梗概（全托档拒绝）。
#[tauri::command]
fn choose_outline(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    run_id: String,
    option_id: String,
    supplement: Option<String>,
) -> Result<ProseCommandOutcome, AppError> {
    tracing::info!(run_id = %run_id, option = %option_id, "IPC 收到梗概选择请求");
    let outcome = state
        .ctx
        .choose_outline(&run_id, &option_id, supplement)?;
    emit_prose_update(&app, &outcome);
    spawn_prose_advance(app, Arc::clone(&state.ctx), outcome.run.id.clone());
    Ok(outcome)
}

/// 作者对修订封顶的稿子做裁决：accept 入稿，revise 带意见重开一轮。
#[tauri::command]
fn resolve_capped(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    run_id: String,
    action: String,
    feedback: Option<String>,
) -> Result<ProseCommandOutcome, AppError> {
    tracing::info!(run_id = %run_id, action = %action, "IPC 收到封顶裁决请求");
    let outcome = state.ctx.resolve_capped(&run_id, &action, feedback)?;
    emit_prose_update(&app, &outcome);
    // accept 后进入 Landed / Finished；revise 后是 Revising。两种都交给推进循环收尾。
    spawn_prose_advance(app, Arc::clone(&state.ctx), outcome.run.id.clone());
    Ok(outcome)
}

/// 原位重写：日常档对最近一拍提修改意见后新建运行，由后台任务推进。
#[tauri::command]
fn revise_last_beat(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
    feedback: String,
) -> Result<ProseCommandOutcome, AppError> {
    tracing::info!(chapter_id = %chapter_id, "IPC 收到原位重写请求");
    let outcome = state
        .ctx
        .revise_last_beat(&book_id, &chapter_id, &feedback)?;
    emit_prose_update(&app, &outcome);
    spawn_prose_advance(app, Arc::clone(&state.ctx), outcome.run.id.clone());
    Ok(outcome)
}

/// 回滚：全托档撤掉 to_beat 起的入稿文本，从该拍重新推进。
#[tauri::command]
fn rollback_prose_run(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    run_id: String,
    to_beat: u64,
) -> Result<ProseCommandOutcome, AppError> {
    tracing::info!(run_id = %run_id, to_beat = to_beat, "IPC 收到回滚请求");
    let outcome = state.ctx.rollback_prose_run(&run_id, to_beat)?;
    emit_prose_update(&app, &outcome);
    spawn_prose_advance(app, Arc::clone(&state.ctx), outcome.run.id.clone());
    Ok(outcome)
}

/// 恢复推进：Drafting / Reviewing / Revising 一律视为从当前拍重新出文。
#[tauri::command]
fn advance_prose_run(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    run_id: String,
) -> Result<ProseCommandOutcome, AppError> {
    tracing::info!(run_id = %run_id, "IPC 收到流水线恢复请求");
    let outcome = state.ctx.resume_prose_run(&run_id)?;
    emit_prose_update(&app, &outcome);
    spawn_prose_advance(app, Arc::clone(&state.ctx), outcome.run.id.clone());
    Ok(outcome)
}

/// 起一个后台任务推进运行，命令立即返回。状态变化走 `prose://update`，
/// 出文增量走 `prose://chunk`，思考/补卡产出等瞬时过程走 `prose://step`；
/// 占用失败只记日志，不重复推进。由 start_prose_run / confirm_prose_card
/// 等命令调用。
fn spawn_prose_advance(app: tauri::AppHandle, ctx: Arc<AppContext>, run_id: String) {
    tauri::async_runtime::spawn(async move {
        if !ctx.prose_try_acquire(&run_id) {
            tracing::warn!(run_id = %run_id, "该运行正在推进中，忽略重复推进请求");
            return;
        }
        let update_emitter = app.clone();
        let step_emitter = app.clone();
        let chunk_emitter = app;
        let advance_ctx = Arc::clone(&ctx);
        let advance_id = run_id.clone();
        let chunk_run_id = run_id.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            advance_ctx.advance_prose_run(
                &advance_id,
                move |update| {
                    if let Err(error) = update_emitter.emit(events::PROSE_UPDATE, update) {
                        tracing::warn!(error = %error, "prose://update 事件发送失败");
                    }
                },
                move |beat, delta| {
                    if let Err(error) = chunk_emitter.emit(
                        events::PROSE_CHUNK,
                        ProseChunk {
                            run_id: chunk_run_id.clone(),
                            beat,
                            delta: delta.to_string(),
                        },
                    ) {
                        tracing::warn!(error = %error, "prose://chunk 事件发送失败");
                    }
                },
                move |step: ProseStep| {
                    if let Err(error) = step_emitter.emit(events::PROSE_STEP, step) {
                        tracing::warn!(error = %error, "prose://step 事件发送失败");
                    }
                },
            )
        })
        .await
        .map_err(|error| AppError::Internal(format!("推进任务异常：{error}")))
        .and_then(|inner| inner);
        ctx.prose_release(&run_id);
        match &result {
            Ok(run) => tracing::info!(run_id = %run_id, state = run.state.as_str(), "推进任务结束"),
            Err(error) => tracing::error!(run_id = %run_id, error = %error, "推进任务失败"),
        }
    });
}

/// 前端关键状态上报：把发送/首增量/复位/报错写进同一份日志文件，
/// 用于对照「后端已完成但前端未复位」类卡死问题。
#[tauri::command]
fn frontend_log(level: String, message: String) {
    match level.as_str() {
        "error" => tracing::error!(target: "frontend", "{message}"),
        "warn" => tracing::warn!(target: "frontend", "{message}"),
        _ => tracing::info!(target: "frontend", "{message}"),
    }
}

#[tauri::command]
fn list_usage(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<UsageDto>, AppError> {
    state.ctx.recent_usage(limit.unwrap_or(50))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // 数据库固定落在系统给应用的 app_data_dir 下。
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("无法解析 app_data_dir：{e}"))?;
            app.manage(init_logging(&data_dir));
            tracing::info!(data_dir = %data_dir.display(), "应用启动");
            let ctx = AppContext::new(&data_dir).map_err(|e| format!("初始化数据层失败：{e}"))?;
            app.manage(AppState { ctx: Arc::new(ctx) });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            list_providers,
            save_provider,
            delete_provider,
            save_model,
            delete_model,
            get_model_preferences,
            set_model_preference,
            fetch_remote_models,
            list_books,
            create_book,
            update_book,
            delete_book,
            list_chapters,
            create_chapter,
            update_chapter,
            list_drafts,
            create_draft,
            update_draft,
            delete_draft,
            list_codex_entities,
            save_codex_entity,
            delete_codex_entity,
            list_codex_entries,
            save_codex_entry,
            delete_codex_entry,
            list_codex_relations,
            save_codex_relation,
            delete_codex_relation,
            list_codex_events,
            save_codex_event,
            delete_codex_event,
            list_codex_proposals,
            decide_codex_proposal,
            extract_codex,
            extract_codex_draft,
            generate_chapter_plan,
            codex_inbox,
            undo_codex_ledger,
            undo_codex_chapter,
            keep_codex_chapter,
            suppress_codex_proposal,
            codex_preview,
            log_codex_maintenance,
            codex_metrics,
            codex_aliases,
            save_codex_alias,
            delete_codex_alias,
            codex_facts,
            save_codex_fact,
            delete_codex_fact,
            codex_states,
            save_codex_state,
            delete_codex_state,
            codex_threads,
            save_codex_thread,
            delete_codex_thread,
            codex_timeline,
            save_codex_timeline,
            codex_knowledge,
            save_codex_knowledge,
            delete_codex_knowledge,
            codex_chapter_summary,
            codex_chapter_summaries,
            save_codex_chapter_summary,
            codex_volume_plans,
            save_codex_volume_plan,
            delete_codex_volume_plan,
            codex_chapter_plan,
            save_codex_chapter_plan,
            codex_style_profile,
            save_codex_style_profile,
            codex_style_samples,
            save_codex_style_sample,
            delete_codex_style_sample,
            codex_options,
            save_codex_options,
            codex_legacy_style_entries,
            generate_stream,
            cancel_generation,
            get_prose_run,
            list_prose_runs,
            cancel_prose_run,
            start_prose_run,
            confirm_prose_card,
            choose_outline,
            resolve_capped,
            advance_prose_run,
            revise_last_beat,
            rollback_prose_run,
            frontend_log,
            list_usage
        ])
        .run(tauri::generate_context!())
        .expect("Tauri 应用启动失败");
}
