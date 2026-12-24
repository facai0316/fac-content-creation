-- 应用级键值配置（如各管线默认模型）。
-- 无外键约束：引用的模型被删时由读取方容错降级，避免级联清理逻辑。
CREATE TABLE IF NOT EXISTS app_settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
