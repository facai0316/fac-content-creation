//! API Key 存储：macOS 走系统钥匙串，其他平台（开发/CI）退回本地文件。
//!
//! 数据库里只保存 `api_key_ref`（如 `keychain://com.writersstudio.app/<provider-id>`）。

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::shared::error::{AppError, AppResult};

pub const KEYCHAIN_SERVICE: &str = "com.writersstudio.app";

pub fn key_ref(provider_id: &str) -> String {
    format!("keychain://{KEYCHAIN_SERVICE}/{provider_id}")
}

pub trait SecretStore: Send + Sync {
    fn set(&self, account: &str, secret: &str) -> AppResult<()>;
    fn get(&self, account: &str) -> AppResult<Option<String>>;
    fn delete(&self, account: &str) -> AppResult<()>;
}

/// 测试与内存态使用。
#[derive(Default)]
pub struct MemorySecretStore {
    inner: Mutex<HashMap<String, String>>,
}

impl SecretStore for MemorySecretStore {
    fn set(&self, account: &str, secret: &str) -> AppResult<()> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| AppError::Secret("密钥表锁损坏".to_string()))?;
        guard.insert(account.to_string(), secret.to_string());
        Ok(())
    }

    fn get(&self, account: &str) -> AppResult<Option<String>> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| AppError::Secret("密钥表锁损坏".to_string()))?;
        Ok(guard.get(account).cloned())
    }

    fn delete(&self, account: &str) -> AppResult<()> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| AppError::Secret("密钥表锁损坏".to_string()))?;
        guard.remove(account);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub struct KeyringSecretStore;

#[cfg(target_os = "macos")]
impl SecretStore for KeyringSecretStore {
    fn set(&self, account: &str, secret: &str) -> AppResult<()> {
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, account)
            .map_err(|e| AppError::Secret(e.to_string()))?;
        entry
            .set_password(secret)
            .map_err(|e| AppError::Secret(e.to_string()))
    }

    fn get(&self, account: &str) -> AppResult<Option<String>> {
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, account)
            .map_err(|e| AppError::Secret(e.to_string()))?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(AppError::Secret(e.to_string())),
        }
    }

    fn delete(&self, account: &str) -> AppResult<()> {
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, account)
            .map_err(|e| AppError::Secret(e.to_string()))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(AppError::Secret(e.to_string())),
        }
    }
}

/// 仅用于非 macOS 的开发/CI 环境，文件权限 0600。生产 macOS 永不走到这里。
pub struct FileSecretStore {
    path: PathBuf,
}

impl FileSecretStore {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
        }
    }

    fn load(&self) -> AppResult<HashMap<String, String>> {
        match fs::read_to_string(&self.path) {
            Ok(raw) => serde_json::from_str(&raw)
                .map_err(|e| AppError::Secret(format!("密钥文件解析失败：{e}"))),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
            Err(err) => Err(AppError::Secret(format!("密钥文件读取失败：{err}"))),
        }
    }

    fn save(&self, map: &HashMap<String, String>) -> AppResult<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| AppError::Secret(format!("密钥目录创建失败：{e}")))?;
        }
        let raw = serde_json::to_string_pretty(map)
            .map_err(|e| AppError::Secret(format!("密钥序列化失败：{e}")))?;
        fs::write(&self.path, raw)
            .map_err(|e| AppError::Secret(format!("密钥文件写入失败：{e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}

impl SecretStore for FileSecretStore {
    fn set(&self, account: &str, secret: &str) -> AppResult<()> {
        let mut map = self.load()?;
        map.insert(account.to_string(), secret.to_string());
        self.save(&map)
    }

    fn get(&self, account: &str) -> AppResult<Option<String>> {
        Ok(self.load()?.get(account).cloned())
    }

    fn delete(&self, account: &str) -> AppResult<()> {
        let mut map = self.load()?;
        map.remove(account);
        self.save(&map)
    }
}

#[cfg(target_os = "macos")]
pub fn default_secret_store(_data_dir: &Path) -> Arc<dyn SecretStore> {
    Arc::new(KeyringSecretStore)
}

#[cfg(not(target_os = "macos"))]
pub fn default_secret_store(data_dir: &Path) -> Arc<dyn SecretStore> {
    Arc::new(FileSecretStore::new(data_dir.join("secrets.dev.json")))
}
