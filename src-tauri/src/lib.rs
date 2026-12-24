//! Tauri 外壳：只做 IPC 转发、事件广播和 app_data_dir 解析，业务逻辑全在 writers-core。

use std::sync::Arc;

use serde::Serialize;
use tauri::{Emitter, Manager, State};
use writers_core::commands::AppContext;
use writers_core::shared::dto::*;
use writers_core::shared::error::AppError;
use writers_core::shared::events::{self, AgentStep, EntityChanged, GenerationChunk};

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

/// 设定提取：内部是一次阻塞的 LLM 调用，必须放到线程池——同步命令跑在
/// 主线程上，回复结束后的自动提取会把整个窗口卡住数秒（转圈、无响应）。
#[tauri::command]
async fn extract_codex(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
    chapter_content: Option<String>,
) -> Result<Vec<CodexProposalDto>, AppError> {
    let ctx = Arc::clone(&state.ctx);
    let emitter = app;
    let emit_chapter_id = chapter_id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ctx.extract_codex(&book_id, &chapter_id, chapter_content.as_deref().unwrap_or(""))
    })
    .await
    .map_err(|error| AppError::Internal(format!("提取任务异常：{error}")))?;
    let _ = emitter.emit(events::CODEX_CHANGED, EntityChanged { id: emit_chapter_id });
    result
}

#[tauri::command]
fn codex_preview(
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
    tail_text: String,
) -> Result<CodexPreviewDto, AppError> {
    state.ctx.codex_preview(&book_id, &chapter_id, &tail_text)
}

/// 流式生成：阻塞读取放在线程池里，正文增量走 `ai://chunk`，react 工具过程走 `ai://step`。
#[tauri::command]
async fn generate_stream(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    generation_id: String,
    request: GenerationRequest,
) -> Result<GenerationResult, AppError> {
    let ctx = Arc::clone(&state.ctx);
    let emitter = app.clone();
    let step_emitter = app;
    tauri::async_runtime::spawn_blocking(move || {
        let emit_handle = emitter.clone();
        let emit_id = generation_id.clone();
        // 命令层已经给 step 填了 generationId，直接转发即可。
        ctx.generate_stream(
            &emit_id,
            &request,
            &mut |delta| {
                let _ = emit_handle.emit(
                    events::AI_CHUNK,
                    GenerationChunk {
                        generation_id: emit_id.clone(),
                        delta: delta.to_string(),
                    },
                );
            },
            &mut |step: AgentStep| {
                let _ = step_emitter.emit(events::AI_STEP, step);
            },
        )
    })
    .await
    .map_err(|error| AppError::Internal(format!("生成任务异常：{error}")))?
}

#[tauri::command]
fn cancel_generation(state: State<'_, AppState>, generation_id: String) {
    state.ctx.cancel_generation(&generation_id);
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
            codex_preview,
            generate_stream,
            cancel_generation,
            list_usage
        ])
        .run(tauri::generate_context!())
        .expect("Tauri 应用启动失败");
}
