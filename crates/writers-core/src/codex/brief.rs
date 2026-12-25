//! 作战图与装配：一次调用产出分层 `Brief`，供续写生成与右栏预览。
//!
//! 各层选取规则（03 阶段计划）：
//! - 基石事实：`is_pinned` 的事实，最多 6 条。
//! - 出场实体：作战图 cast 与 location + 正文尾部命中实体名或别名（整体出现）。
//! - 秘密关系：仅当相关剧情线出现在作战图 threads 时注入。
//! - 待处理剧情线：到期的伏笔 + 超过 20 章未推进的矛盾，最多 5 条。
//! - 知情边界：仅 `knowledge_enabled` 开启时装配作者手动标记的记录。
//! - 压缩只是兜底：超预算先裁可选事实（保底线：每个出场实体至少留 1 条
//!   身份事实），再裁前情摘要；被裁条目记录进 `dropped`。

use std::collections::HashMap;

use rusqlite::Connection;

use crate::commands::codex::fact::to_fact_dto;
use crate::commands::codex::options::codex_knowledge_enabled;
use crate::commands::codex::state::to_state_dto;
use crate::commands::codex::thread::to_thread_dto;
use crate::commands::codex::to_relation_dto;
use crate::llm::estimate_tokens;
use crate::shared::dto::{CodexFactDto, CodexRelationDto, CodexStateDto, CodexThreadDto};
use crate::shared::error::AppResult;
use crate::store::codex::{self, range};

use super::budget::{BUDGET_FACTS, BUDGET_RECAP, STALE_CONFLICT_CHAPTERS};
use super::layers;

// ---------- 装配结果 DTO ----------

/// 按出场实体分组的事实：一句话简介 + 当前有效事实/状态/一跳关系。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityFacts {
    pub entity_id: String,
    pub name: String,
    pub category: String,
    pub summary: String,
    pub facts: Vec<CodexFactDto>,
    pub states: Vec<CodexStateDto>,
    pub relations: Vec<CodexRelationDto>,
}

/// 一条知情记录的展示：谁 + 目标（已解析为可读文本）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeLine {
    pub who: String,
    pub target: String,
}

/// 知情边界：出场角色已知道的目标 + 尚不知情的相关出场人物。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeBoundary {
    pub known: Vec<KnowledgeLine>,
    pub unknown: Vec<KnowledgeLine>,
}

/// 前情：上一章摘要与情绪落点、当前卷目标与基调。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recap {
    pub previous_summary: Option<String>,
    pub previous_mood: Option<String>,
    pub volume_goal: Option<String>,
    pub volume_tone: Option<String>,
}

/// 本章作战图：实体与剧情线已解析为名字，渲染免二次查询。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterPlanBrief {
    pub intent: String,
    pub goal: String,
    pub cast: Vec<String>,
    pub location: Option<String>,
    pub threads: Vec<String>,
    pub ending_mood: String,
}

/// 分层装配结果。文风层留位置（06 阶段填充），不进 Brief。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Brief {
    /// 基石事实（作者钉选，最多 6 条）。
    pub cornerstone: Vec<CodexFactDto>,
    /// 本章相关事实，按出场实体分组。
    pub facts: Vec<EntityFacts>,
    /// 待处理剧情线（到期伏笔 + 长期未推进的矛盾）。
    pub threads: Vec<CodexThreadDto>,
    /// 知情边界（knowledge_enabled 开启时才有内容）。
    pub knowledge: KnowledgeBoundary,
    /// 前情。
    pub recap: Recap,
    /// 本章作战图。
    pub plan: Option<ChapterPlanBrief>,
    /// 本章新生效的事实与状态（渲染为「本章刚发生变化」）。
    pub fresh: Vec<String>,
}

/// 逐层 token 估算（estimate_tokens 口径）。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BriefTokens {
    pub system: usize,
    pub style: usize,
    pub cornerstone: usize,
    pub facts: usize,
    pub threads: usize,
    pub recap_plan: usize,
    pub tail: usize,
}

/// 右栏预览：Brief + 文风段 + 逐层 token + 被裁掉的条目。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BriefPreview {
    pub brief: Brief,
    /// 文风段正文（空 = 未配置或全部被预算裁掉）。
    pub style: String,
    pub tokens: BriefTokens,
    pub dropped: Vec<String>,
}

// ---------- 标签与工具 ----------

pub(crate) const FACET_LABELS: &[(&str, &str)] = &[
    ("identity", "身份"),
    ("appearance", "外貌"),
    ("habit", "习惯"),
    ("ability", "能力"),
    ("travel", "行踪"),
    ("daily", "日常"),
    ("detail", "细节"),
    ("rule", "规则"),
];

const STATE_KEY_LABELS: &[(&str, &str)] = &[
    ("location", "位置"),
    ("possession", "持有"),
    ("role", "职责"),
    ("goal", "目标"),
    ("mood", "情绪"),
    ("health", "健康"),
];

const CATEGORY_LABELS: &[(&str, &str)] = &[
    ("character", "角色"),
    ("faction", "势力"),
    ("location", "地点"),
    ("item", "物品"),
    ("creature", "生灵"),
    ("concept", "概念"),
];

const THREAD_KIND_LABELS: &[(&str, &str)] = &[
    ("conflict", "矛盾"),
    ("foreshadow", "伏笔"),
    ("hook", "看点"),
];

pub(crate) fn label_of(table: &[(&'static str, &'static str)], key: &str) -> &'static str {
    table
        .iter()
        .find(|(value, _)| *value == key)
        .map(|(_, label)| *label)
        .unwrap_or("未知")
}

pub(crate) fn category_label(category: &str) -> &'static str {
    label_of(CATEGORY_LABELS, category)
}

pub(crate) fn thread_kind_label(kind: &str) -> &'static str {
    label_of(THREAD_KIND_LABELS, kind)
}

pub(crate) fn state_key_label(key: &str) -> &'static str {
    label_of(STATE_KEY_LABELS, key)
}

/// 事实压缩优先级：habit / identity / daily 优先保留，数值越小越优先。
fn facet_keep_rank(facet: &str) -> usize {
    match facet {
        "habit" => 0,
        "identity" => 1,
        "daily" => 2,
        "appearance" => 3,
        "ability" => 4,
        "travel" => 5,
        "detail" => 6,
        "rule" => 7,
        _ => 8,
    }
}

fn json_ids(raw: &str) -> Vec<String> {
    serde_json::from_str(raw).unwrap_or_default()
}

// ---------- 装配入口 ----------

impl crate::commands::AppContext {
    /// 装配本章 Brief。`tail_text` 是正文尾部（含章节标题），用于实体识别。
    pub fn assemble_brief(
        &self,
        book_id: &str,
        chapter_id: &str,
        tail_text: &str,
    ) -> AppResult<BriefPreview> {
        self.store()
            .with_conn(|conn| assemble_brief_conn(conn, book_id, chapter_id, tail_text))
    }
}

/// 纯函数装配（AppContext 与测试共用）。
pub fn assemble_brief_conn(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
    tail_text: &str,
) -> AppResult<BriefPreview> {
    let order = range::chapter_order(conn, chapter_id)?;
    let entities = codex::list_entities(conn, book_id)?;
    let entity_by_id: HashMap<&str, &codex::EntityRecord> = entities
        .iter()
        .map(|entity| (entity.id.as_str(), entity))
        .collect();

    // 作战图：cast / location / threads。
    let plan_record = codex::find_chapter_plan(conn, chapter_id)?;
    let (cast_ids, plan_location, plan_thread_ids) = match &plan_record {
        Some(plan) => (
            json_ids(&plan.cast),
            plan.location_id.clone(),
            json_ids(&plan.threads),
        ),
        None => (Vec::new(), None, Vec::new()),
    };

    // 出场实体：作战图点名的在前，正文尾部命中的在后。
    // 别名以 codex_alias 为准（实体名本身也是一条别名），整体出现才算命中。
    let mut present: Vec<String> = Vec::new();
    let mark_present = |id: &str, present: &mut Vec<String>| {
        if entity_by_id.contains_key(id) && !present.iter().any(|item| item == id) {
            present.push(id.to_string());
        }
    };
    for id in cast_ids.iter().chain(plan_location.iter()) {
        mark_present(id, &mut present);
    }
    let tail_lower = tail_text.to_lowercase();
    for alias in codex::list_aliases(conn, book_id)? {
        if !tail_lower.contains(&alias.alias.to_lowercase()) {
            continue;
        }
        mark_present(&alias.entity_id, &mut present);
    }

    // 当前章有效的账目。
    let facts = codex::list_facts_valid_at(conn, book_id, chapter_id)?;
    let states = codex::list_states_valid_at(conn, book_id, chapter_id)?;
    let relations = codex::list_relations_valid_at(conn, book_id, chapter_id)?;
    let all_threads = codex::list_threads(conn, book_id)?;

    // 秘密关系门控：相关剧情线出现在作战图 threads 里才注入
    // （相关 = 该线的 parties 同时包含关系的两端）。
    let plan_threads: Vec<&codex::ThreadRecord> = plan_thread_ids
        .iter()
        .filter_map(|id| all_threads.iter().find(|thread| &thread.id == id))
        .collect();
    let secret_allowed = |relation: &codex::RelationRecord| -> bool {
        plan_threads.iter().any(|thread| {
            let parties = json_ids(&thread.parties);
            parties.contains(&relation.from_id) && parties.contains(&relation.to_id)
        })
    };

    // 分组。
    let mut groups: Vec<EntityFacts> = present
        .iter()
        .filter_map(|id| entity_by_id.get(id.as_str()))
        .map(|entity| EntityFacts {
            entity_id: entity.id.clone(),
            name: entity.name.clone(),
            category: entity.category.clone(),
            summary: entity.summary.clone(),
            facts: Vec::new(),
            states: Vec::new(),
            relations: Vec::new(),
        })
        .collect();
    let group_index: HashMap<String, usize> = groups
        .iter()
        .enumerate()
        .map(|(index, group)| (group.entity_id.clone(), index))
        .collect();

    for fact in &facts {
        let Some(entity_id) = fact.entity_id.as_deref() else {
            continue;
        };
        if let Some(&index) = group_index.get(entity_id) {
            groups[index].facts.push(to_fact_dto(fact.clone()));
        }
    }
    for state in &states {
        if let Some(&index) = group_index.get(state.entity_id.as_str()) {
            groups[index].states.push(to_state_dto(state.clone()));
        }
    }
    for relation in &relations {
        if relation.is_secret && !secret_allowed(relation) {
            continue;
        }
        for side in [&relation.from_id, &relation.to_id] {
            if let Some(&index) = group_index.get(side.as_str()) {
                groups[index]
                    .relations
                    .push(to_relation_dto(conn, relation.clone())?);
            }
        }
    }
    // 组内事实按保留优先级排序（habit / identity / daily 在前）。
    for group in &mut groups {
        group.facts.sort_by_key(|fact| facet_keep_rank(&fact.facet));
    }

    // 基石事实：钉选的条目，最多 6 条。
    let cornerstone: Vec<CodexFactDto> = facts
        .iter()
        .filter(|fact| fact.is_pinned)
        .take(6)
        .cloned()
        .map(to_fact_dto)
        .collect();

    // 本章新生效：事实与状态逐条列出。
    let entity_name =
        |id: Option<&String>| -> String {
            id.and_then(|id| entity_by_id.get(id.as_str()))
                .map(|entity| entity.name.clone())
                .unwrap_or_else(|| "全书".to_string())
        };
    let mut fresh = Vec::new();
    for fact in facts
        .iter()
        .filter(|f| f.from_chapter_id.as_deref() == Some(chapter_id))
    {
        fresh.push(format!(
            "{}：{}「{}」",
            entity_name(fact.entity_id.as_ref()),
            label_of(FACET_LABELS, &fact.facet),
            fact.text
        ));
    }
    for state in states
        .iter()
        .filter(|s| s.from_chapter_id.as_deref() == Some(chapter_id))
    {
        fresh.push(format!(
            "{}：状态 {}→{}",
            entity_name(Some(&state.entity_id)),
            label_of(STATE_KEY_LABELS, &state.key),
            state.value
        ));
    }

    // 待处理剧情线：到期伏笔 + 超过 20 章未推进的矛盾，最多 5 条。
    let order_of = |chapter: &Option<String>| -> AppResult<Option<i64>> {
        Ok(match chapter {
            Some(id) => Some(range::chapter_order(conn, id)?),
            None => None,
        })
    };
    let mut pending: Vec<&codex::ThreadRecord> = Vec::new();
    for thread in &all_threads {
        match thread.kind.as_str() {
            "foreshadow" if matches!(thread.status.as_str(), "open" | "advancing") => {
                if let Some(due) = order_of(&thread.due_chapter_id)? {
                    if due <= order {
                        pending.push(thread);
                    }
                }
            }
            "conflict" if thread.status == "open" => {
                let last_touch = order_of(&thread.last_beat_chapter_id)?
                    .or(order_of(&thread.planted_chapter_id)?);
                if let Some(last) = last_touch {
                    if order - last > STALE_CONFLICT_CHAPTERS {
                        pending.push(thread);
                    }
                }
            }
            _ => {}
        }
    }
    pending.truncate(5);
    let threads = pending.into_iter().cloned().map(to_thread_dto).collect();

    // 前情：上一章摘要与情绪落点；区间覆盖当前章的卷计划。
    let previous = range::chapter_id_at_order(conn, book_id, order - 1)?;
    let previous_summary = previous
        .as_deref()
        .map(|id| codex::find_chapter_summary(conn, id))
        .transpose()?
        .flatten();
    let volume = codex::list_volume_plans(conn, book_id)?
        .into_iter()
        .find(|volume| {
            let from_ok = match &volume.from_chapter_id {
                None => true,
                Some(id) => range::chapter_order(conn, id)
                    .map(|from| from <= order)
                    .unwrap_or(false),
            };
            let to_ok = match &volume.to_chapter_id {
                None => true,
                Some(id) => range::chapter_order(conn, id)
                    .map(|to| to >= order)
                    .unwrap_or(false),
            };
            from_ok && to_ok
        });
    let recap = Recap {
        previous_summary: previous_summary.as_ref().map(|r| r.summary.clone()),
        previous_mood: previous_summary
            .as_ref()
            .map(|r| r.ending_mood.clone())
            .filter(|mood| !mood.is_empty()),
        volume_goal: volume
            .as_ref()
            .map(|v| v.goal.clone())
            .filter(|goal| !goal.is_empty()),
        volume_tone: volume
            .as_ref()
            .map(|v| v.tone.clone())
            .filter(|tone| !tone.is_empty()),
    };

    // 作战图（实体与剧情线解析为名字）。
    let plan = plan_record.map(|record| ChapterPlanBrief {
        intent: record.intent.clone(),
        goal: record.goal.clone(),
        cast: cast_ids
            .iter()
            .filter_map(|id| entity_by_id.get(id.as_str()))
            .map(|entity| entity.name.clone())
            .collect(),
        location: plan_location
            .as_deref()
            .and_then(|id| entity_by_id.get(id))
            .map(|entity| entity.name.clone()),
        threads: plan_thread_ids
            .iter()
            .filter_map(|id| all_threads.iter().find(|thread| &thread.id == id))
            .map(|thread| thread.title.clone())
            .collect(),
        ending_mood: record.ending_mood.clone(),
    });

    // 知情边界。
    let knowledge = assemble_knowledge(
        conn,
        book_id,
        order,
        &entities,
        &present,
        &groups,
        &facts,
        &records_knowledge(conn, book_id)?,
    )?;

    let mut brief = Brief {
        cornerstone,
        facts: groups,
        threads,
        knowledge,
        recap,
        plan,
        fresh,
    };

    // 压缩兜底：先裁可选事实（保底线），再裁前情摘要。
    let mut dropped = Vec::new();
    compress_facts(&mut brief, &mut dropped);
    compress_recap(&mut brief, &mut dropped);

    // 文风段：禁用词、必守写法、本章出场人物口吻与启用中的样章。
    let name_of = |id: &str| -> Option<String> {
        entity_by_id.get(id).map(|entity| entity.name.clone())
    };
    let style = super::style::load_style_conn(conn, book_id, &present, name_of)?;

    // 逐层 token 估算。
    let tokens = BriefTokens {
        system: estimate_tokens(&layers::render_system(None)),
        style: super::style::style_tokens(&style),
        cornerstone: estimate_tokens(&layers::render_cornerstone(&brief)),
        facts: estimate_tokens(&layers::render_facts(&brief)),
        threads: estimate_tokens(&layers::render_threads(&brief)),
        recap_plan: estimate_tokens(&layers::render_recap_and_plan(&brief)),
        tail: estimate_tokens(tail_text),
    };

    Ok(BriefPreview {
        brief,
        style,
        tokens,
        dropped,
    })
}

fn records_knowledge(conn: &Connection, book_id: &str) -> AppResult<Vec<codex::KnowledgeRecord>> {
    codex::list_knowledge(conn, book_id)
}

/// 知情边界：只列作者手动标记过的记录。
/// 已知 = 出场角色在当前章前学到的目标；尚不知情 = 秘密关系与被标记
/// 知情的事实对应的相关出场人物（出场角色中还没有对应知情记录的人）。
#[allow(clippy::too_many_arguments)]
fn assemble_knowledge(
    conn: &Connection,
    book_id: &str,
    order: i64,
    entities: &[codex::EntityRecord],
    present: &[String],
    groups: &[EntityFacts],
    facts: &[codex::FactRecord],
    records: &[codex::KnowledgeRecord],
) -> AppResult<KnowledgeBoundary> {
    let mut boundary = KnowledgeBoundary::default();
    if !codex_knowledge_enabled(conn, book_id)? {
        return Ok(boundary);
    }
    let entity_name = |id: &str| -> String {
        entities
            .iter()
            .find(|entity| entity.id == id)
            .map(|entity| entity.name.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let is_present = |id: &str| present.iter().any(|item| item == id);
    let learned_in_time = |record: &codex::KnowledgeRecord| -> AppResult<bool> {
        Ok(match &record.learned_chapter_id {
            None => true,
            Some(id) => range::chapter_order(conn, id)? <= order,
        })
    };

    // 目标描述：事实文本 / 关系双方 / 剧情线标题。
    let describe_target = |record: &codex::KnowledgeRecord| -> AppResult<String> {
        Ok(match record.target_type.as_str() {
            "fact" => codex::find_fact(conn, &record.target_id)?
                .map(|fact| format!("事实「{}」", fact.text))
                .unwrap_or_else(|| format!("事实 {}", record.target_id)),
            "relation" => codex::find_relation(conn, &record.target_id)?
                .map(|relation| {
                    format!(
                        "{}与{}的关系「{}」",
                        entity_name(&relation.from_id),
                        entity_name(&relation.to_id),
                        relation.relation
                    )
                })
                .unwrap_or_else(|| format!("关系 {}", record.target_id)),
            "thread" => codex::find_thread(conn, &record.target_id)?
                .map(|thread| format!("剧情线「{}」", thread.title))
                .unwrap_or_else(|| format!("剧情线 {}", record.target_id)),
            _ => record.target_id.clone(),
        })
    };

    // 已知情：出场角色、当前章前学到的目标。
    for record in records {
        if !learned_in_time(record)? || !is_present(&record.knower_id) {
            continue;
        }
        boundary.known.push(KnowledgeLine {
            who: entity_name(&record.knower_id),
            target: describe_target(record)?,
        });
    }

    // 尚不知情的目标：本章注入的秘密关系 + 作者标记过知情的事实。
    let mut unknown_about: Vec<(String, &str, String)> = Vec::new(); // (描述, 类型, id)
    for group in groups {
        for relation in &group.relations {
            if relation.is_secret {
                unknown_about.push((
                    format!(
                        "{}与{}的关系「{}」",
                        relation.from_name, relation.to_name, relation.relation
                    ),
                    "relation",
                    relation.id.clone(),
                ));
            }
        }
    }
    for fact in facts {
        let marked = records
            .iter()
            .any(|record| record.target_type == "fact" && record.target_id == fact.id);
        if marked {
            let who = fact
                .entity_id
                .as_deref()
                .map(&entity_name)
                .unwrap_or_else(|| "全书".to_string());
            unknown_about.push((format!("{}的事实「{}」", who, fact.text), "fact", fact.id.clone()));
        }
    }
    for (target, kind, id) in &unknown_about {
        for entity in entities
            .iter()
            .filter(|e| e.category == "character" && is_present(&e.id))
        {
            let knows = records.iter().any(|record| {
                record.knower_id == entity.id
                    && record.target_type == *kind
                    && match *kind {
                        // 事实按文本对应：同类替换重记后 id 会变，文本不变。
                        "fact" => codex::find_fact(conn, &record.target_id)
                            .ok()
                            .flatten()
                            .map(|known| {
                                facts.iter().any(|fact| &fact.id == id && fact.text == known.text)
                            })
                            .unwrap_or(false),
                        _ => record.target_id == *id,
                    }
            });
            if !knows {
                boundary.unknown.push(KnowledgeLine {
                    who: entity.name.clone(),
                    target: target.clone(),
                });
            }
        }
    }
    Ok(boundary)
}

/// 本章相关事实超预算时裁可选事实：每个出场实体保底 1 条身份事实
/// （无身份事实则首条）与全部状态；被裁条目记入 dropped。
fn compress_facts(brief: &mut Brief, dropped: &mut Vec<String>) {
    if estimate_tokens(&layers::render_facts(brief)) <= BUDGET_FACTS {
        return;
    }
    // 候选 = 非保底事实，按「先裁低优先级」排序；保底事实（每组的
    // 身份事实或首条）不进候选，因此任何组不会被裁到一条不剩。
    let mut candidates: Vec<(String, String, usize)> = Vec::new(); // (entity_id, fact_id, rank)
    for group in &brief.facts {
        let floor = group
            .facts
            .iter()
            .position(|fact| fact.facet == "identity")
            .unwrap_or(0);
        for (index, fact) in group.facts.iter().enumerate() {
            if index != floor {
                candidates.push((
                    group.entity_id.clone(),
                    fact.id.clone(),
                    facet_keep_rank(&fact.facet),
                ));
            }
        }
    }
    candidates.sort_by_key(|&(_, _, rank)| std::cmp::Reverse(rank));
    for (entity_id, fact_id, _) in candidates {
        if estimate_tokens(&layers::render_facts(brief)) <= BUDGET_FACTS {
            break;
        }
        let Some(group) = brief.facts.iter_mut().find(|g| g.entity_id == entity_id) else {
            continue;
        };
        if group.facts.len() <= 1 {
            continue;
        }
        let Some(index) = group.facts.iter().position(|fact| fact.id == fact_id) else {
            continue;
        };
        let fact = group.facts.remove(index);
        dropped.push(format!(
            "{}：{}「{}」",
            group.name,
            label_of(FACET_LABELS, &fact.facet),
            fact.text
        ));
    }
}

/// 前情与本章计划超预算时裁前情摘要（逐步收缩到预算内）。
fn compress_recap(brief: &mut Brief, dropped: &mut Vec<String>) {
    let tokens = |brief: &Brief| estimate_tokens(&layers::render_recap_and_plan(brief));
    if tokens(brief) <= BUDGET_RECAP {
        return;
    }
    let Some(summary) = brief.recap.previous_summary.clone() else {
        return;
    };
    let original = summary.clone();
    let mut clipped = summary;
    while tokens(brief) > BUDGET_RECAP && clipped.chars().count() > 60 {
        let keep = clipped.chars().count() * 3 / 4;
        clipped = clipped.chars().take(keep).collect();
        brief.recap.previous_summary = Some(clipped.clone());
    }
    if clipped != original {
        dropped.push("前情摘要已按预算截断".to_string());
    }
}
