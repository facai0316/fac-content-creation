//! codex 账本（ADR 0005）：实体 / 别名 / 事实 / 状态 / 关系 / 剧情线 / 时间线 /
//! 知情 / 章摘要 / 作战图 / 文风 / 提案，外加章节区间工具（range）与写入端校验（validate）。
//!
//! aliases、parties、beats 等 JSON 列以 TEXT 落库，解析在调用方完成，store 只搬运字符串。
//! 子模块全部在 `codex::` 下重导出，兼容旧调用方。

pub mod alias;
pub mod entry;
pub mod entity;
pub mod event;
pub mod fact;
pub mod knowledge;
pub mod ledger;
pub mod maintenance;
pub mod plan;
pub mod proposal;
pub mod range;
pub mod relation;
pub mod state;
pub mod style;
pub mod summary;
pub mod thread;
pub mod timeline;
pub mod validate;

pub use alias::*;
pub use entry::*;
pub use entity::*;
pub use event::*;
pub use fact::*;
pub use knowledge::*;
pub use ledger::*;
pub use maintenance::{insert_maintenance, maintenance_rows, MaintenanceRow, MAINTENANCE_SURFACES};
pub use plan::{
    delete_chapter_plan, delete_volume_plan, find_chapter_plan, find_volume_plan,
    insert_chapter_plan, insert_volume_plan, list_chapter_plans, list_volume_plans,
    parse_beats, parse_constraints, update_chapter_plan, update_volume_plan, upsert_chapter_plan,
    validate_beats, validate_constraints, Beat, ChapterPlanRecord, VolumePlanRecord,
};
pub use proposal::*;
pub use range::{chapter_id_at_order, chapter_order, is_valid_at};
pub use relation::*;
pub use state::*;
pub use style::*;
pub use summary::*;
pub use thread::{
    delete_thread, find_thread, insert_thread, list_threads, list_threads_by_status,
    update_thread, ThreadRecord,
};
pub use timeline::*;

// ---------- 枚举可选值 ----------

pub const FACT_FACETS: &[&str] = &[
    "identity", "appearance", "habit", "ability", "travel", "daily", "detail", "rule",
];

pub const STATE_KEYS: &[&str] = &["location", "possession", "role", "goal", "mood", "health"];

pub const THREAD_KINDS: &[&str] = &["conflict", "foreshadow", "hook"];

pub const THREAD_STATUSES: &[&str] =
    &["open", "advancing", "paid_off", "abandoned", "delivered"];

pub const KNOWLEDGE_TARGET_TYPES: &[&str] = &["fact", "relation", "thread"];

pub const KNOWLEDGE_HOW: &[&str] = &["seen", "told", "inferred"];

pub const ORIGINS: &[&str] = &["manual", "ai"];
