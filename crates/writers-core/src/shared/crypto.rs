//! 通用对称加密：盐派生密钥 → AES-256-GCM 认证加密 → base64 密文。
//!
//! 参照 fac-data 的 shared/crypto 同款实现：密钥不落盘，由应用侧盐文件经
//! HKDF-SHA256 派生；明文密钥全链路不落日志。防"数据库文件被单独拷走时
//! API Key 泄露"，属混淆级保护，不防整机磁盘被获取。

use aes_gcm::aead::generic_array::GenericArray;
use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use hkdf::Hkdf;
use rand::distributions::Alphanumeric;
use rand::Rng;
use sha2::Sha256;

use crate::shared::error::{AppError, AppResult};

/// HKDF 派生的 info 版本标识：算法升级可换 info 平滑迁移。
const KEY_INFO: &[u8] = b"writers-studio-secret-v1";

/// 盐长度（字母 + 数字字符数）。
const SALT_LEN: usize = 32;

/// AES-GCM nonce 字节数（GCM 标准 96 bit）。
const NONCE_LEN: usize = 12;

/// HKDF-SHA256 从盐派生 32 字节密钥：盐作为 IKM，info 携带用途版本。
pub fn derive_key(salt: &str) -> AppResult<[u8; 32]> {
    if salt.is_empty() {
        return Err(AppError::Validation("密钥盐不能为空".to_string()));
    }
    let hk = Hkdf::<Sha256>::new(None, salt.as_bytes());
    let mut key = [0u8; 32];
    hk.expand(KEY_INFO, &mut key)
        .map_err(|e| AppError::Internal(format!("密钥派生失败: {e}")))?;
    Ok(key)
}

/// AES-256-GCM 加密：随机 12 字节 nonce，输出 `base64(nonce ‖ ciphertext)`。
pub fn encrypt(key: &[u8; 32], plaintext: &str) -> AppResult<String> {
    let cipher = Aes256Gcm::new(GenericArray::from_slice(key));
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let ct = cipher
        .encrypt(&nonce, plaintext.as_bytes())
        .map_err(|e| AppError::Internal(format!("加密失败: {e}")))?;
    let mut packed = Vec::with_capacity(NONCE_LEN + ct.len());
    packed.extend_from_slice(nonce.as_slice());
    packed.extend_from_slice(&ct);
    Ok(B64.encode(packed))
}

/// 解密 `base64(nonce ‖ ciphertext)`；认证失败（篡改/密钥不匹配）→ 报错，不静默还原。
pub fn decrypt(key: &[u8; 32], ciphertext_b64: &str) -> AppResult<String> {
    let packed = B64
        .decode(ciphertext_b64)
        .map_err(|e| AppError::Internal(format!("密文不是合法 base64: {e}")))?;
    if packed.len() <= NONCE_LEN {
        return Err(AppError::Internal("密文长度不足（缺少 nonce 或密文体）".to_string()));
    }
    let (nonce, ct) = packed.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new(GenericArray::from_slice(key));
    let pt = cipher
        .decrypt(Nonce::from_slice(nonce), ct)
        .map_err(|_| AppError::Internal("解密失败：密文被篡改或密钥不匹配".to_string()))?;
    String::from_utf8(pt).map_err(|_| AppError::Internal("解密结果不是合法 UTF-8".to_string()))
}

/// 生成随机 32 字符盐（字母 + 数字，加密安全随机）。
pub fn generate_salt() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(SALT_LEN)
        .map(char::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_keeps_multibyte_plaintext() {
        let salt = generate_salt();
        let key = derive_key(&salt).expect("派生密钥");
        let plaintext = "sk-test-中文🎉";
        let ct = encrypt(&key, plaintext).expect("加密");
        assert_ne!(ct, plaintext, "密文不同于明文");
        assert_eq!(decrypt(&key, &ct).expect("解密"), plaintext);
    }

    #[test]
    fn same_salt_derives_same_key() {
        let salt = generate_salt();
        let k1 = derive_key(&salt).expect("派生 k1");
        let k2 = derive_key(&salt).expect("派生 k2");
        assert_eq!(k1, k2);
        assert_ne!(k1, derive_key(&generate_salt()).expect("派生 k3"));
    }

    #[test]
    fn tampered_ciphertext_is_rejected() {
        let key = derive_key(&generate_salt()).expect("派生密钥");
        let ct = encrypt(&key, "secret").expect("加密");
        assert!(decrypt(&key, &ct).is_ok());
        let tampered = format!("{ct}!");
        assert!(decrypt(&key, &tampered).is_err());
    }
}
