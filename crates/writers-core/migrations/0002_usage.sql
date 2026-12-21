-- 0002_usage：每次生成调用记一条用量，供后续「运营 & 数据」页聚合。
-- 刻意不建外键：书籍/供应商删除后，历史用量仍应保留。

CREATE TABLE usage_log (
    id                TEXT PRIMARY KEY,
    provider_id       TEXT,
    model_id          TEXT,
    model_name        TEXT NOT NULL,
    book_id           TEXT,
    chapter_id        TEXT,
    action            TEXT NOT NULL,
    status            TEXT NOT NULL,
    prompt_tokens     INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    total_tokens      INTEGER NOT NULL DEFAULT 0,
    created_at        TEXT NOT NULL
);

CREATE INDEX idx_usage_created ON usage_log (created_at DESC);
