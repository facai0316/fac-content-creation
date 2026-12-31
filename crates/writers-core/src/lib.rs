//! writers-core：写作台的数据与业务核心。
//!
//! 模块依赖方向（单向，shared 是叶子）：
//! commands -> agent -> codex -> { store, llm } -> shared

pub mod agent;
pub mod background;
pub mod codex;
pub mod commands;
pub mod llm;
pub mod shared;
pub mod store;
pub mod sync;

pub use shared::error::{AppError, AppResult};
