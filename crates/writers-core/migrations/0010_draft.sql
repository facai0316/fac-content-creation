-- 0010_draft：书级讨论草稿。多份草稿挂书、不挂章；随书删除级联清理。
-- 草稿保存不触碰 book.updated_at，书架排序不受草稿自动保存影响。

CREATE TABLE draft (
    id         TEXT PRIMARY KEY,
    book_id    TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    content    TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_draft_book ON draft (book_id, updated_at);
