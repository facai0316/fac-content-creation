//! 分层渲染：system 与 user 提示的文本结构（ADR 0005 §4）。
//!
//! 层没有内容就不渲染、不凑数。同一组渲染函数同时供讨论消息装配与
//! 右栏逐层 token 估算使用。

use super::brief::{
    category_label, label_of, state_key_label, thread_kind_label, Brief, FACET_LABELS,
};

/// system 前缀（纪律 + 文风）保持稳定以便缓存；文风内容由 06 阶段填充。
pub fn render_system(style: Option<&str>) -> String {
    let mut text = String::from(
        "[角色与纪律]\n\
         你是中文小说写作助手，与作者共同创作。只输出可以直接使用的正文或明确的问题清单；\
         不要寒暄，不要复述任务，不要解释你的思路。保持既定人称、语气与节奏，不擅自引入新设定。\n\
         你知道全部设定。若下方给出知情边界，你写的人物只知道边界内的事。",
    );
    text.push_str(&append_style(&text, style.unwrap_or("")));
    text
}

/// 把文风段追加到既有 system 之后（react 循环会替换纪律 system，文风段
/// 仍排在纪律之后，一次会话内内容不变以便缓存）。文风为空时原样返回。
pub fn append_style(system: &str, style: &str) -> String {
    let style = style.trim();
    if style.is_empty() {
        return system.to_string();
    }
    format!("{system}\n\n[文风]\n{style}")
}

/// user 消息里随请求变化的动态片段（Brief 之外的上下文）。
pub struct RenderContext<'a> {
    pub book_title: &'a str,
    pub synopsis: Option<&'a str>,
    /// 「第 5 章 雪夜来客 · 已写 1200 字」。
    pub chapter_line: &'a str,
    /// 正文尾部（已按段落对齐截断）。
    pub tail: &'a str,
    /// 偷懒模式分段上下文（【本章分段清单】等三块，已拼好）；空 = 非分段轮。
    pub segment_blocks: &'a str,
    /// 任务指令。
    pub task: &'a str,
}

/// user 消息各节的固定顺序（03 阶段计划的提示结构）：
/// 作品 → 基石设定 → 本章刚发生变化 → 本章相关事实 → 待处理剧情线 →
/// 知情边界 → 前情 → 本章计划 → 正文最近内容 → 任务。
pub fn render_user(brief: &Brief, ctx: &RenderContext<'_>) -> String {
    let synopsis = ctx
        .synopsis
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("（未填写，按正文推断）");
    let mut user = format!("【作品】《{}》{}\n", ctx.book_title, synopsis);
    for section in [
        render_cornerstone(brief),
        render_fresh(brief),
        render_facts(brief),
        render_threads(brief),
        render_knowledge(brief),
        render_recap(brief),
        render_plan(brief),
    ] {
        if section.is_empty() {
            continue;
        }
        user.push_str(&section);
        user.push('\n');
    }
    user.push_str(&format!(
        "【正文最近内容】{}\n{}\n",
        ctx.chapter_line, ctx.tail
    ));
    // 分段上下文排在正文尾部之后、任务之前：清单与待入稿片段是写段的直接依据。
    if !ctx.segment_blocks.trim().is_empty() {
        user.push_str(ctx.segment_blocks);
        user.push('\n');
    }
    user.push_str(&format!("【任务】\n{}", ctx.task));
    user
}

// ---------- 各层渲染（渲染 + 逐层 token 估算共用） ----------

pub fn render_cornerstone(brief: &Brief) -> String {
    if brief.cornerstone.is_empty() {
        return String::new();
    }
    let mut text = String::from("【基石设定】\n");
    for fact in &brief.cornerstone {
        text.push_str(&format!("· {}\n", fact.text));
    }
    text
}

pub fn render_fresh(brief: &Brief) -> String {
    if brief.fresh.is_empty() {
        return String::new();
    }
    let mut text = String::from("【本章刚发生变化】\n");
    for line in &brief.fresh {
        text.push_str(&format!("· {line}\n"));
    }
    text
}

pub fn render_facts(brief: &Brief) -> String {
    if brief.facts.is_empty() {
        return String::new();
    }
    let mut text = String::from("【本章相关事实】\n");
    for group in &brief.facts {
        text.push_str(&format!(
            "■ {}（{}）｜{}\n",
            group.name,
            category_label(&group.category),
            group.summary
        ));
        if !group.facts.is_empty() {
            let facts = group
                .facts
                .iter()
                .map(|fact| {
                    format!(
                        "{}：{}",
                        label_of(FACET_LABELS, &fact.facet),
                        fact.text
                    )
                })
                .collect::<Vec<_>>()
                .join("；");
            text.push_str(&format!("  事实：{facts}\n"));
        }
        if !group.states.is_empty() {
            let states = group
                .states
                .iter()
                .map(|state| format!("{}={}", state_key_label(&state.key), state.value))
                .collect::<Vec<_>>()
                .join("；");
            text.push_str(&format!("  状态：{states}\n"));
        }
        if !group.relations.is_empty() {
            let relations = group
                .relations
                .iter()
                .map(|relation| {
                    let other = if relation.from_id == group.entity_id {
                        &relation.to_name
                    } else {
                        &relation.from_name
                    };
                    let secret = if relation.is_secret { "（秘密）" } else { "" };
                    format!("{other}={relation}{secret}", relation = relation.relation)
                })
                .collect::<Vec<_>>()
                .join("；");
            text.push_str(&format!("  关系：{relations}\n"));
        }
    }
    text
}

pub fn render_threads(brief: &Brief) -> String {
    if brief.threads.is_empty() {
        return String::new();
    }
    let mut text = String::from("【待处理剧情线】\n");
    for thread in &brief.threads {
        text.push_str(&format!(
            "· 【{}】{}：{}\n",
            thread_kind_label(&thread.kind),
            thread.title,
            thread.summary
        ));
    }
    text
}

pub fn render_knowledge(brief: &Brief) -> String {
    if brief.knowledge.known.is_empty() && brief.knowledge.unknown.is_empty() {
        return String::new();
    }
    let mut text = String::from("【知情边界】\n");
    for line in &brief.knowledge.known {
        text.push_str(&format!("· {} 已知道：{}\n", line.who, line.target));
    }
    for line in &brief.knowledge.unknown {
        text.push_str(&format!("· {} 尚不知情：{}\n", line.who, line.target));
    }
    text
}

pub fn render_recap(brief: &Brief) -> String {
    let mut lines = Vec::new();
    if let Some(summary) = brief
        .recap
        .previous_summary
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        match brief
            .recap
            .previous_mood
            .as_deref()
            .map(str::trim)
            .filter(|mood| !mood.is_empty())
        {
            Some(mood) => lines.push(format!("上一章：{summary}（情绪落点：{mood}）")),
            None => lines.push(format!("上一章：{summary}")),
        }
    }
    if let Some(goal) = brief
        .recap
        .volume_goal
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        match brief
            .recap
            .volume_tone
            .as_deref()
            .map(str::trim)
            .filter(|tone| !tone.is_empty())
        {
            Some(tone) => lines.push(format!("本卷目标：{goal}（基调：{tone}）")),
            None => lines.push(format!("本卷目标：{goal}")),
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut text = String::from("【前情】\n");
    for line in lines {
        text.push_str(&format!("{line}\n"));
    }
    text
}

pub fn render_plan(brief: &Brief) -> String {
    let Some(plan) = &brief.plan else {
        return String::new();
    };
    let mut lines = Vec::new();
    for (label, value) in [
        ("意向", Some(plan.intent.as_str())),
        ("目标", Some(plan.goal.as_str())),
    ] {
        let value = value.map(str::trim).filter(|text| !text.is_empty());
        if let Some(value) = value {
            lines.push(format!("{label}：{value}"));
        }
    }
    if !plan.cast.is_empty() {
        lines.push(format!("出场：{}", plan.cast.join("、")));
    }
    if let Some(location) = plan.location.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        lines.push(format!("地点：{location}"));
    }
    if !plan.threads.is_empty() {
        lines.push(format!("剧情线：{}", plan.threads.join("、")));
    }
    if !plan.ending_mood.trim().is_empty() {
        lines.push(format!("情绪落点：{}", plan.ending_mood.trim()));
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut text = String::from("【本章计划】\n");
    for line in lines {
        text.push_str(&format!("{line}\n"));
    }
    text
}

/// 前情 + 本章计划两层合并的 token 估算口径（共用预算 1,200）。
pub fn render_recap_and_plan(brief: &Brief) -> String {
    let mut text = render_recap(brief);
    text.push_str(&render_plan(brief));
    text
}
