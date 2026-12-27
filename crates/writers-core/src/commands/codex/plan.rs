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
实体名与剧情线标题必须从给定的【候选实体】【未收口的剧情线】里选，不要编造。\
另外输出 beats（节拍数组，3 到 6 个，按发生顺序）与 constraints（本章禁令，字符串数组，可以为空）。\
每个节拍包含：cast（出场实体名数组，只能从【候选实体】里选）、goal（本拍要达成什么，一句话）、\
obstacle（阻碍是什么，一句话）、entryState（入场时的局面，一句话）、exitState（离场时应变成的状态，一句话）。\
禁令写具体的事，例如「不开新剧情线」「不引入新角色」。\
硬性字数限制：每条禁令不超过 50 字，超过会被校验拒绝；\
goal、obstacle、entryState、exitState 各写一句话，不要展开成段落。";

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
        beats: codex::parse_beats(&record.beats),
        constraints: codex::parse_constraints(&record.constraints),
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
    /// 网关与模型参数在这里解析后交给 `generate_chapter_plan_with`；
    /// 编排工具 generate_card（ADR 0008）复用同一个核心实现。
    pub fn generate_chapter_plan(
        &self,
        book_id: &str,
        chapter_id: &str,
        intent: Option<String>,
    ) -> AppResult<CodexChapterPlanDto> {
        let (provider_record, model_record) =
            self.resolve_model_for_slot(crate::shared::dto::ModelSlot::Discuss, None)?;
        let gateway = self.gateway_for(&provider_record)?;
        generate_chapter_plan_with(
            self.store.as_ref(),
            &gateway,
            &model_record.name,
            model_record.temperature,
            book_id,
            chapter_id,
            intent,
            None,
        )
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
        // 禁令归一校验：不合格直接报错，不静默修正。
        let constraints = codex::validate_constraints(&input.constraints.unwrap_or_else(|| {
            existing
                .as_ref()
                .map(|record| codex::parse_constraints(&record.constraints))
                .unwrap_or_default()
        }))?;
        let beats = input.beats.unwrap_or_else(|| {
            existing
                .as_ref()
                .map(|record| codex::parse_beats(&record.beats))
                .unwrap_or_default()
        });
        // 节拍校验：剔除无效实体 id。
        let (beats, _) = self
            .store
            .with_conn(|conn| codex::validate_beats(conn, book_id, &beats))?;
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
            beats: serde_json::to_string(&beats).unwrap_or_else(|_| "[]".to_string()),
            constraints: serde_json::to_string(&constraints).unwrap_or_else(|_| "[]".to_string()),
            updated_at: now_iso(),
        };
        self.store
            .with_conn(|conn| codex::upsert_chapter_plan(conn, &record))?;
        Ok(to_chapter_plan_dto(record))
    }
}

/// 补卡流式回调（ADR 0008 编排工具 generate_card 用）：`on_reasoning` 收
/// 思考增量，`on_delta` 收正文增量。作战图面板入口不传（保持非流式）。
pub struct PlanStreamHooks<'a> {
    pub on_reasoning: &'a mut dyn FnMut(&str),
    pub on_delta: &'a mut dyn FnMut(&str),
}

/// 生成作战图的核心实现（ADR 0008）：网关与模型参数由调用方注入——
/// `AppContext::generate_chapter_plan` 解析 discuss 槽位模型后转发，
/// 写作编排工具 `generate_card` 用 discuss 槽位网关直接调用，两条路径
/// 共享同一份提示词装配与校验落库逻辑。校验失败（如禁令超过 50 字）
/// 以 Err 返回，调用方（工具）可让模型自纠重试。
/// `hooks` 有值时走流式网关（增量原样透传给调用方），否则保持非流式。
pub fn generate_chapter_plan_with(
    store: &crate::store::Store,
    gateway: &dyn ModelGateway,
    model: &str,
    temperature: f64,
    book_id: &str,
    chapter_id: &str,
    intent: Option<String>,
    mut hooks: Option<PlanStreamHooks<'_>>,
) -> AppResult<CodexChapterPlanDto> {
    let intent = intent.unwrap_or_default();
    let (book_title, chapter_title, chapter_number, context) = store.with_conn(|conn| {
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

    let prompt = format!(
        "【作品】《{title}》\n【本章】第 {number} 章 {chapter}\n\n{context}\n\n请根据以上信息生成本章作战图。",
        title = book_title,
        number = chapter_number,
        chapter = chapter_title,
        context = context,
    );
    let request = crate::llm::ChatRequest {
        model: model.to_string(),
        temperature,
        messages: vec![
            crate::llm::ChatMessage::system(PLAN_SYSTEM.to_string()),
            crate::llm::ChatMessage::user(prompt),
        ],
        tools: Vec::new(),
        cancel: None,
        thinking_effort: None,
    };
    let response = match hooks.as_mut() {
        Some(hooks) => {
            let on_reasoning = &mut *hooks.on_reasoning;
            let on_delta = &mut *hooks.on_delta;
            gateway.chat_stream(
                request,
                &mut |delta| {
                    on_delta(delta);
                    true
                },
                on_reasoning,
                &mut |_, _, _| {},
            )?
        }
        None => gateway.chat(request)?,
    };

    store.with_conn(|conn| {
        super::writeback::build_chapter_plan_from_output(
            conn,
            book_id,
            chapter_id,
            &intent,
            &response.content,
        )
    })
}
