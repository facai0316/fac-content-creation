-- 0001_init：四张基础表 provider / model / book / chapter
-- 说明：API Key 不落库，provider.api_key_ref 只保存钥匙串引用。

CREATE TABLE provider (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    kind        TEXT NOT NULL,
    base_url    TEXT NOT NULL,
    api_key_ref TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE model (
    id             TEXT PRIMARY KEY,
    provider_id    TEXT NOT NULL REFERENCES provider (id) ON DELETE CASCADE,
    name           TEXT NOT NULL,
    display_name   TEXT NOT NULL,
    context_window INTEGER NOT NULL DEFAULT 32000,
    temperature    REAL NOT NULL DEFAULT 0.7,
    is_default     INTEGER NOT NULL DEFAULT 0,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    UNIQUE (provider_id, name)
);

CREATE INDEX idx_model_provider ON model (provider_id);

CREATE TABLE book (
    id         TEXT PRIMARY KEY,
    title      TEXT NOT NULL,
    subtitle   TEXT,
    synopsis   TEXT,
    status     TEXT NOT NULL DEFAULT 'draft',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE chapter (
    id          TEXT PRIMARY KEY,
    book_id     TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    title       TEXT NOT NULL,
    order_index INTEGER NOT NULL DEFAULT 0,
    content     TEXT NOT NULL DEFAULT '',
    word_count  INTEGER NOT NULL DEFAULT 0,
    status      TEXT NOT NULL DEFAULT 'draft',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE INDEX idx_chapter_book ON chapter (book_id, order_index);
