//! writers-core：写作台的数据与业务核心。
//!
//! 五模块依赖方向（单向，shared 是叶子）：
//! commands -> agent -> llm -> shared
//!     └────> store ────────┘

pub mod agent;
pub mod commands;
pub mod llm;
pub mod shared;
pub mod store;

pub use shared::error::{AppError, AppResult};
