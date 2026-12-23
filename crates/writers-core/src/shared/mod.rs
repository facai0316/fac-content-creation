//! shared：DTO、错误、事件的叶子模块。
//!
//! 依赖规则：shared 不依赖 crate 内任何其他模块，其余模块单向依赖它。

pub mod crypto;
pub mod dto;
pub mod error;
pub mod events;

use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// 统一的时间戳格式：UTC RFC3339，便于前端直接 `new Date()`。
pub fn now_iso() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}
