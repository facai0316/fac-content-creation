-- API Key 加密存储：value 为 AES-256-GCM 密文（base64(nonce‖ct)），
-- 密钥由应用侧盐文件派生，数据库内不出现明文。
CREATE TABLE IF NOT EXISTS secret (
  account TEXT PRIMARY KEY,
  value   TEXT NOT NULL
);
