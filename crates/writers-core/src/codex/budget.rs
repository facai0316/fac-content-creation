//! 各层 token 预算（ADR 0005 §4）。预算按「中文 1 字约 2 token」折算给足，
//! 正常情况不触发压缩——token 不是约束，注意力才是。预算是上限不是填充
//! 目标：该层没有内容就不渲染、不凑数。

/// 角色与纪律（system）。
pub const BUDGET_SYSTEM: usize = 200;
/// 文风（system，06 阶段填充）。按中文 1 字约 2 token 折算：800 字样章约 1,600 token，加档案余量。
pub const BUDGET_STYLE: usize = 2_000;
/// 基石事实。
pub const BUDGET_CORNERSTONE: usize = 800;
/// 本章相关事实。
pub const BUDGET_FACTS: usize = 1_600;
/// 待处理剧情线。
pub const BUDGET_THREADS: usize = 300;
/// 前情与本章计划。
pub const BUDGET_RECAP: usize = 1_200;
/// 正文尾部（不压缩）。
pub const BUDGET_TAIL: usize = 3_000;

/// 长期未推进的矛盾阈值：最近推进距今超过 20 章。
pub const STALE_CONFLICT_CHAPTERS: i64 = 20;
