//! 作战图命令：卷计划（按书增删改查）与章计划（按章读取、按章 upsert）。

use crate::commands::AppContext;
use crate::llm::ModelGateway;
use crate::shared::dto::{
    CodexChapterPlanDto, CodexChapterPlanInput, CodexVolumePlanDto, CodexVolumePlanInput,
};
use crate::shared::error::{AppError, AppResult};
use crate::shared::now_iso;
use crate::store::codex;

const PLAN_SYSTEM: &str = "你是小说写作助手，负责生成本章作战图。只输出一个 JSON 对象，不要输出其他文字。\
字段（camelCase）：goal（本章目标，一句话）、cast（出场实体名数组）、location（本章主要地点名或 null）、\
threads（本章要推进的剧情线标题数组）、endingMood（预期的情绪落点）。\
实体名与剧情线标题必须从给定的【候选实体】【未收口的剧情线】里选，不要编造。";

fn to_volume_dto(record: codex::VolumePlanRecord) -> CodexVolumePlanDto {
    CodexVolumePlanDto {
        id: record.id,
        book_id: record.book_id,
        title: record.title,
        from_chapter_id: record.from_chapter_id,
        to_chapter_id: record.to_chapter_id,
        goal: record.goal,
        planned_ending: record.planned_ending,
        tone: record.tone,
        created_at: record.created_at,
        updated_at: record.updated_at,
    }
}

fn to_chapter_plan_dto(record: codex::ChapterPlanRecord) -> CodexChapterPlanDto {
    CodexChapterPlanDto {
        chapter_id: record.chapter_id,
        book_id: record.book_id,
        intent: record.intent,
        goal: record.goal,
        cast: serde_json::from_str(&record.cast).unwrap_or_default(),
        location_id: record.location_id,
        threads: serde_json::from_str(&record.threads).unwrap_or_default(),
        ending_mood: record.ending_mood,
        conflicts: record.conflicts,
        updated_at: record.updated_at,
    }
}

impl AppContext {
    pub fn codex_volume_plans(&self, book_id: &str) -> AppResult<Vec<CodexVolumePlanDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::list_volume_plans(conn, book_id))?
            .into_iter()
            .map(to_volume_dto)
            .collect())
    }

    pub fn save_codex_volume_plan(
        &self,
        book_id: &str,
        input: CodexVolumePlanInput,
    ) -> AppResult<CodexVolumePlanDto> {
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err(AppError::Validation("卷计划标题不能为空".to_string()));
        }

        let now = now_iso();
        let record = match &input.id {
            Some(id) => {
                let mut record = self
                    .store
                    .with_conn(|conn| codex::find_volume_plan(conn, id))?
                    .ok_or_else(|| AppError::NotFound(format!("卷计划 {id}")))?;
                record.title = title;
                if input.from_chapter_id.is_some() {
                    record.from_chapter_id = input.from_chapter_id;
                }
                if input.to_chapter_id.is_some() {
                    record.to_chapter_id = input.to_chapter_id;
                }
                if let Some(goal) = input.goal {
                    record.goal = goal;
                }
                if let Some(planned_ending) = input.planned_ending {
                    record.planned_ending = planned_ending;
                }
                if let Some(tone) = input.tone {
                    record.tone = tone;
                }
                record.updated_at = now;
                self.store
                    .with_conn(|conn| codex::update_volume_plan(conn, &record))?;
                record
            }
            None => {
                let record = codex::VolumePlanRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    book_id: book_id.to_string(),
                    title,
                    from_chapter_id: input.from_chapter_id,
                    to_chapter_id: input.to_chapter_id,
                    goal: input.goal.unwrap_or_default(),
                    planned_ending: input.planned_ending.unwrap_or_default(),
                    tone: input.tone.unwrap_or_default(),
                    created_at: now.clone(),
                    updated_at: now,
                };
                self.store
                    .with_conn(|conn| codex::insert_volume_plan(conn, &record))?;
                record
            }
        };
        Ok(to_volume_dto(record))
    }

    pub fn delete_codex_volume_plan(&self, id: &str) -> AppResult<()> {
        let affected = self
            .store
            .with_conn(|conn| codex::delete_volume_plan(conn, id))?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("卷计划 {id}")));
        }
        Ok(())
    }

    /// 单章作战图；没有时返回空。
    pub fn codex_chapter_plan(
        &self,
        chapter_id: &str,
    ) -> AppResult<Option<CodexChapterPlanDto>> {
        Ok(self
            .store
            .with_conn(|conn| codex::find_chapter_plan(conn, chapter_id))?
            .map(to_chapter_plan_dto))
    }

    /// 生成作战图：把意向、当前卷计划、上一章摘要、未收口的剧情线、出场候选
    /// 实体的一句话简介交给模型，要求返回结构化结果并做确定性写前检查。
    /// 意向为空也允许生成（只根据账目生成）。一次非流式调用，不挂载工具。
    pub fn generate_chapter_plan(
        &self,
        book_id: &str,
        chapter_id: &str,
        intent: Option<String>,
    ) -> AppResult<CodexChapterPlanDto> {
        let intent = intent.unwrap_or_default();
        let (book_title, chapter_title, chapter_number, context) = self.store.with_conn(|conn| {
            let book = crate::store::book::find(conn, book_id)?
                .map(|row| row.book)
                .ok_or_else(|| AppError::NotFound(format!("书籍 {book_id}")))?;
            let chapter = crate::store::chapter::find(conn, chapter_id)?
                .ok_or_else(|| AppError::NotFound(format!("章节 {chapter_id}")))?;
            if chapter.book_id != book_id {
                return Err(AppError::Validation("章节不属于这本书".to_string()));
            }
            let number = chapter.order_index + 1;
            let order = crate::store::codex::chapter_order(conn, chapter_id)?;

            let mut lines = Vec::new();
            if !intent.trim().is_empty() {
                lines.push(format!("【作者意向】{}", intent.trim()));
            }
            // 当前卷计划。
            {
                let volume = crate::store::codex::list_volume_plans(conn, book_id)?
                    .into_iter()
                    .find(|plan| {
                        let from_ok = plan
                            .from_chapter_id
                            .as_deref()
                            .map(|id| crate::store::codex::chapter_order(conn, id).map(|f| f <= number).unwrap_or(false))
                            .unwrap_or(true);
                        let to_ok = plan
                            .to_chapter_id
                            .as_deref()
                            .map(|id| crate::store::codex::chapter_order(conn, id).map(|t| t >= number).unwrap_or(false))
                            .unwrap_or(true);
                        from_ok && to_ok
                    });
                if let Some(volume) = volume {
                    lines.push(format!(
                        "【本卷计划】{}：目标 {}，基调 {}",
                        volume.title, volume.goal, volume.tone
                    ));
                }
            }
            // 上一章摘要与情绪落点。
            let previous = crate::store::codex::chapter_id_at_order(conn, book_id, number - 1)?;
            if let Some(previous_id) = previous {
                if let Some(summary) =
                    crate::store::codex::find_chapter_summary(conn, &previous_id)?
                {
                    lines.push(format!(
                        "【上一章】摘要：{}；情绪落点：{}",
                        summary.summary, summary.ending_mood
                    ));
                }
            }
            // 未收口的剧情线。
            let open: Vec<String> = crate::store::codex::list_threads(conn, book_id)?
                .into_iter()
                .filter(|thread| matches!(thread.status.as_str(), "open" | "advancing"))
                .map(|thread| format!("- 「{}」{}：{}", thread.title, thread.kind, thread.summary))
                .collect();
            if !open.is_empty() {
                lines.push("【未收口的剧情线】\n".to_string() + &open.join("\n"));
            }
            // 出场候选实体的一句话简介。
            let candidates: Vec<String> = crate::store::codex::list_entities(conn, book_id)?
                .into_iter()
                .filter(|entity| entity.status == "active")
                .map(|entity| format!("- {}（{}）：{}", entity.name, entity.category, entity.summary))
                .collect();
            if !candidates.is_empty() {
                lines.push("【候选实体】\n".to_string() + &candidates.join("\n"));
            }
            let _ = order;
            Ok((book.title, chapter.title, number, lines.join("\n\n")))
        })?;

        let (provider_record, model_record) =
            self.resolve_model_for_slot(crate::shared::dto::ModelSlot::Discuss, None)?;
        let gateway = self.gateway_for(&provider_record)?;
        let prompt = format!(
            "【作品】《{title}》\n【本章】第 {number} 章 {chapter}\n\n{context}\n\n请根据以上信息生成本章作战图。",
            title = book_title,
            number = chapter_number,
            chapter = chapter_title,
            context = context,
        );
        let response = gateway.chat(crate::llm::ChatRequest {
            model: model_record.name.clone(),
            temperature: model_record.temperature,
            messages: vec![
                crate::llm::ChatMessage::system(PLAN_SYSTEM.to_string()),
                crate::llm::ChatMessage::user(prompt),
            ],
            tools: Vec::new(),
            cancel: None,
        })?;

        self.store.with_conn(|conn| {
            super::writeback::build_chapter_plan_from_output(
                conn,
                book_id,
                chapter_id,
                &intent,
                &response.content,
            )
        })
    }

    pub fn save_codex_chapter_plan(
        &self,
        book_id: &str,
        input: CodexChapterPlanInput,
    ) -> AppResult<CodexChapterPlanDto> {
        // 章节必须属于本书。
        self.store
            .with_conn(|conn| super::chapter_order_in_book(conn, book_id, &input.chapter_id))?;
        // 未给出的字段沿用现值，避免局部保存清掉其他字段。
        let existing = self
            .store
            .with_conn(|conn| codex::find_chapter_plan(conn, &input.chapter_id))?;
        let record = codex::ChapterPlanRecord {
            chapter_id: input.chapter_id,
            book_id: book_id.to_string(),
            intent: input.intent.unwrap_or_else(|| {
                existing.as_ref().map(|r| r.intent.clone()).unwrap_or_default()
            }),
            goal: input
                .goal
                .unwrap_or_else(|| existing.as_ref().map(|r| r.goal.clone()).unwrap_or_default()),
            cast: serde_json::to_string(&input.cast.unwrap_or_else(|| {
                existing
                    .as_ref()
                    .and_then(|r| serde_json::from_str::<Vec<String>>(&r.cast).ok())
                    .unwrap_or_default()
            }))
            .unwrap_or_else(|_| "[]".to_string()),
            location_id: input
                .location_id
                .or_else(|| existing.as_ref().and_then(|r| r.location_id.clone())),
            threads: serde_json::to_string(&input.threads.unwrap_or_else(|| {
                existing
                    .as_ref()
                    .and_then(|r| serde_json::from_str::<Vec<String>>(&r.threads).ok())
                    .unwrap_or_default()
            }))
            .unwrap_or_else(|_| "[]".to_string()),
            ending_mood: input.ending_mood.unwrap_or_else(|| {
                existing
                    .as_ref()
                    .map(|r| r.ending_mood.clone())
                    .unwrap_or_default()
            }),
            conflicts: input
                .conflicts
                .unwrap_or_else(|| existing.as_ref().map(|r| r.conflicts.clone()).unwrap_or_else(|| "[]".to_string())),
            updated_at: now_iso(),
        };
        self.store
            .with_conn(|conn| codex::upsert_chapter_plan(conn, &record))?;
        Ok(to_chapter_plan_dto(record))
    }
}
