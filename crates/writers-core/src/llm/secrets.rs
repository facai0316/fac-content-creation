//! API Key 存储：AES-256-GCM 加密后存 SQLite `secret` 表。
//!
//! 密钥由应用侧盐文件（`<data_dir>/secret.salt`）经 HKDF 派生，盐与库分离，
//! 防"数据库文件被单独拷走时 Key 泄露"。数据库的 provider 表只保存
//! `api_key_ref`（如 `db://secret/<provider-id>`）引用，不出现明文；
//! 明文全链路不落日志。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::shared::crypto;
use crate::shared::error::{AppError, AppResult};
use crate::store::Store;

/// 盐文件名（位于 app_data_dir）。
const SALT_FILE: &str = "secret.salt";

/// `api_key_ref` 引用前缀。
pub const SECRET_REF_PREFIX: &str = "db://secret/";

pub fn key_ref(account: &str) -> String {
    format!("{SECRET_REF_PREFIX}{account}")
}

pub trait SecretStore: Send + Sync {
    fn set(&self, account: &str, secret: &str) -> AppResult<()>;
    fn get(&self, account: &str) -> AppResult<Option<String>>;
    fn delete(&self, account: &str) -> AppResult<()>;
}

/// 测试与内存态使用。
#[derive(Default)]
pub struct MemorySecretStore {
    inner: Mutex<std::collections::HashMap<String, String>>,
}

impl SecretStore for MemorySecretStore {
    fn set(&self, account: &str, secret: &str) -> AppResult<()> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| AppError::Internal("密钥表锁损坏".to_string()))?;
        guard.insert(account.to_string(), secret.to_string());
        Ok(())
    }

    fn get(&self, account: &str) -> AppResult<Option<String>> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| AppError::Internal("密钥表锁损坏".to_string()))?;
        Ok(guard.get(account).cloned())
    }

    fn delete(&self, account: &str) -> AppResult<()> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| AppError::Internal("密钥表锁损坏".to_string()))?;
        guard.remove(account);
        Ok(())
    }
}

/// 生产实现：密文落 SQLite `secret` 表，加解密密钥由盐文件派生后驻内存。
pub struct SqliteSecretStore {
    store: Arc<Store>,
    key: Arc<[u8; 32]>,
}

impl SqliteSecretStore {
    /// 初始化：读取（或首次生成）盐文件 → 派生密钥。盐文件不存在则创建。
    pub fn open(store: Arc<Store>, data_dir: impl AsRef<Path>) -> AppResult<Self> {
        let salt_path: PathBuf = data_dir.as_ref().join(SALT_FILE);
        let salt = match std::fs::read_to_string(&salt_path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let salt = crypto::generate_salt();
                if let Some(parent) = salt_path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        AppError::Internal(format!(
                            "无法创建数据目录 {}: {e}",
                            parent.display()
                        ))
                    })?;
                }
                std::fs::write(&salt_path, &salt)
                    .map_err(|e| AppError::Internal(format!("盐文件写入失败: {e}")))?;
                salt
            }
            Err(err) => {
                return Err(AppError::Internal(format!("盐文件读取失败: {err}")))
            }
        };
        Ok(Self {
            store,
            key: Arc::new(crypto::derive_key(salt.trim())?),
        })
    }
}

impl SecretStore for SqliteSecretStore {
    fn set(&self, account: &str, secret: &str) -> AppResult<()> {
        let value = crypto::encrypt(&self.key, secret)?;
        self.store.with_conn(|conn| {
            conn.execute(
                "INSERT INTO secret (account, value) VALUES (?1, ?2)
                 ON CONFLICT(account) DO UPDATE SET value = excluded.value",
                rusqlite::params![account, value],
            )?;
            Ok(())
        })
    }

    fn get(&self, account: &str) -> AppResult<Option<String>> {
        self.store.with_conn(|conn| {
            let value: Option<String> = conn
                .query_row(
                    "SELECT value FROM secret WHERE account = ?1",
                    rusqlite::params![account],
                    |row| row.get(0),
                )
                .map(Some)
                .or_else(|e| match e {
                    rusqlite::Error::QueryReturnedNoRows => Ok(None),
                    other => Err(other),
                })?;
            value
                .map(|ct| crypto::decrypt(&self.key, &ct))
                .transpose()
        })
    }

    fn delete(&self, account: &str) -> AppResult<()> {
        self.store.with_conn(|conn| {
            conn.execute(
                "DELETE FROM secret WHERE account = ?1",
                rusqlite::params![account],
            )?;
            Ok(())
        })
    }
}

/// 生产入口：SQLite 加密存储（盐文件在 data_dir，与库分离）。
pub fn default_secret_store(
    store: Arc<Store>,
    data_dir: impl AsRef<Path>,
) -> AppResult<Arc<dyn SecretStore>> {
    Ok(Arc::new(SqliteSecretStore::open(store, data_dir)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_in_memory() -> SqliteSecretStore {
        let store = Arc::new(Store::open_in_memory().expect("内存库"));
        let dir = std::env::temp_dir().join(format!("writers-secrets-{}", uuid::Uuid::new_v4()));
        SqliteSecretStore::open(store, dir).expect("构建密钥库")
    }

    #[test]
    fn set_get_delete_roundtrip() {
        let store = store_in_memory();
        store.set("provider-1", "sk-test-中文").expect("写入");
        assert_eq!(
            store.get("provider-1").expect("读取"),
            Some("sk-test-中文".to_string())
        );
        // 表里只能是密文
        let raw: String = store
            .store
            .with_conn(|conn| {
                Ok(conn.query_row(
                    "SELECT value FROM secret WHERE account = 'provider-1'",
                    [],
                    |row| row.get(0),
                )?)
            })
            .expect("读密文");
        assert!(!raw.contains("sk-test"), "库内不允许出现明文 Key");
        store.delete("provider-1").expect("删除");
        assert_eq!(store.get("provider-1").expect("读取"), None);
    }

    #[test]
    fn salt_change_makes_ciphertext_undecryptable() {
        let store = store_in_memory();
        store.set("provider-1", "sk-a").expect("写入");
        let dir = std::env::temp_dir().join(format!("writers-secrets-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("建目录");
        std::fs::write(dir.join(SALT_FILE), crypto::generate_salt()).expect("换盐");
        let rotated = SqliteSecretStore::open(Arc::clone(&store.store), &dir).expect("换盐后重建");
        assert!(rotated.get("provider-1").is_err(), "盐不匹配 → 解密失败，提示重新录入");
    }
}
