//! Tauri 外壳：只做 IPC 转发、事件广播和 app_data_dir 解析，业务逻辑全在 writers-core。

use std::sync::Arc;

use serde::Serialize;
use tauri::{Emitter, Manager, State};
use writers_core::commands::AppContext;
use writers_core::shared::dto::*;
use writers_core::shared::error::AppError;
use writers_core::shared::events::{self, EntityChanged, GenerationChunk};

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

#[tauri::command]
fn generate_text(
    state: State<'_, AppState>,
    request: AgentRequest,
) -> Result<AgentResponse, AppError> {
    state.ctx.generate(request)
}

/// 流式生成：阻塞读取放在线程池里，每个增量通过 `ai://chunk` 推给前端。
#[tauri::command]
async fn generate_stream(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    generation_id: String,
    request: GenerationRequest,
) -> Result<GenerationResult, AppError> {
    let ctx = Arc::clone(&state.ctx);
    let emitter = app.clone();
    let target_id = generation_id.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let emit_handle = emitter.clone();
        let emit_id = target_id.clone();
        ctx.generate_stream(&target_id, &request, &mut |delta| {
            let _ = emit_handle.emit(
                events::AI_CHUNK,
                GenerationChunk {
                    generation_id: emit_id.clone(),
                    delta: delta.to_string(),
                },
            );
        })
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
            fetch_remote_models,
            list_books,
            create_book,
            delete_book,
            list_chapters,
            create_chapter,
            update_chapter,
            generate_text,
            generate_stream,
            cancel_generation,
            list_usage
        ])
        .run(tauri::generate_context!())
        .expect("Tauri 应用启动失败");
}
