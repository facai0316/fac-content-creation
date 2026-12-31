//! remote：与哑文件柜服务器（sync_server.py）的 HTTP 交互。
//!
//! GET 读文件 + ETag；PUT 带 If-Match（CAS 防两台设备互踩）+ X-Auth-Token；
//! 409 表示另一台设备刚传过，返回重试信号。超时 30s，错误信息带响应体。

use std::io::Read;
use std::time::Duration;

use ureq::{Agent, AgentBuilder};

use crate::shared::error::{AppError, AppResult};

pub struct RemoteConfig {
    pub url: String,
    pub token: String,
}

pub struct FetchResult {
    pub bytes: Vec<u8>,
    pub etag: Option<String>,
}

/// 上传结果：成功，或 409（另一台设备抢先，需重走下载合并）。
pub enum UploadOutcome {
    Uploaded,
    Conflict,
}

/// GET 拉取远端库。服务器上还没有文件（首次同步）返回 None。
pub fn fetch(agent: &Agent, config: &RemoteConfig) -> AppResult<Option<FetchResult>> {
    let response = match agent.get(&config.url).set("X-Auth-Token", &config.token).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(ureq::Error::Status(code, response)) => {
            return Err(AppError::Network(format!(
                "拉取远端数据失败（HTTP {code}）：{}",
                body_text(response)
            )));
        }
        Err(other) => {
            return Err(AppError::Network(format!("拉取远端数据失败：{other}")));
        }
    };
    let etag = response.header("ETag").map(str::to_string);
    let mut bytes = Vec::new();
    response
        .into_reader()
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::Network(format!("远端数据读取失败：{error}")))?;
    Ok(Some(FetchResult { bytes, etag }))
}

/// PUT 上传快照。带 If-Match（首次上传无 ETag 则不带）；409 返回 Conflict。
pub fn upload(
    agent: &Agent,
    config: &RemoteConfig,
    etag: Option<&str>,
    body: Vec<u8>,
) -> AppResult<UploadOutcome> {
    let mut request = agent
        .put(&config.url)
        .set("X-Auth-Token", &config.token)
        .set("Content-Type", "application/octet-stream");
    if let Some(etag) = etag {
        request = request.set("If-Match", etag);
    }
    match request.send_bytes(&body) {
        Ok(_) => Ok(UploadOutcome::Uploaded),
        Err(ureq::Error::Status(409, _)) => Ok(UploadOutcome::Conflict),
        Err(ureq::Error::Status(code, response)) => Err(AppError::Network(format!(
            "上传远端数据失败（HTTP {code}）：{}",
            body_text(response)
        ))),
        Err(other) => Err(AppError::Network(format!("上传远端数据失败：{other}"))),
    }
}

/// 错误响应体转文本（服务器 send_error 返回 HTML 说明，读出便于排障）。
fn body_text(response: ureq::Response) -> String {
    response
        .into_string()
        .unwrap_or_else(|_| "（响应体不可读）".to_string())
        .chars()
        .take(500)
        .collect()
}

pub fn build_agent() -> Agent {
    AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .build()
}
