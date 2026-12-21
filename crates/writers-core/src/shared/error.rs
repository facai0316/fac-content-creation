//! 领域错误：所有对外命令统一返回 `AppError`，序列化后前端拿到 `{ code, message }`。

use serde::{Serialize, Serializer};

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("参数不合法：{0}")]
    Validation(String),
    #[error("未找到：{0}")]
    NotFound(String),
    #[error("数据库错误：{0}")]
    Database(#[from] rusqlite::Error),
    #[error("密钥存储错误：{0}")]
    Secret(String),
    #[error("尚未配置模型：{0}")]
    MissingModel(String),
    #[error("API Key 无效或缺失：{0}")]
    InvalidKey(String),
    #[error("生成已取消")]
    Cancelled,
    #[error("网络请求失败：{0}")]
    Network(String),
    #[error("供应商返回错误：{0}")]
    Provider(String),
    #[error("内部错误：{0}")]
    Internal(String),
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            AppError::Validation(_) => "validation",
            AppError::NotFound(_) => "not_found",
            AppError::Database(_) => "database",
            AppError::Secret(_) => "secret",
            AppError::MissingModel(_) => "missing_model",
            AppError::InvalidKey(_) => "invalid_key",
            AppError::Cancelled => "cancelled",
            AppError::Network(_) => "network",
            AppError::Provider(_) => "provider",
            AppError::Internal(_) => "internal",
        }
    }
}

#[derive(Serialize)]
struct WireError<'a> {
    code: &'a str,
    message: String,
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireError {
            code: self.code(),
            message: self.to_string(),
        }
        .serialize(serializer)
    }
}
