//! 上下文装配器（ADR 0005 §4）：一次装配产出分层 `Brief`，
//! 续写生成与右栏预览共用。各层选取规则在 `brief.rs`，提示文本结构在
//! `layers.rs`，token 预算常量在 `budget.rs`。文风层只留位置，内容由
//! 06 阶段填充。

pub mod brief;
pub mod budget;
pub mod layers;
pub mod style;

pub use brief::{
    assemble_brief_conn, Brief, BriefPreview, BriefTokens, ChapterPlanBrief, EntityFacts,
    KnowledgeBoundary, KnowledgeLine, Recap,
};
pub use layers::{append_style, render_system, render_user, RenderContext};
pub use style::{load_style_conn, render_style_body, style_tokens, StyleParts};
