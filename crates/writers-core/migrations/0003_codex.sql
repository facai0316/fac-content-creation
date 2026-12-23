-- 0003_codex：设定集五张表。
-- 实体 = 图谱节点（身份）；条目 = 挂在实体上的描述知识（entity_id 为 NULL 时是全书级条目）；
-- 关系 = 带章节生效区间的边（变化 = 关旧行 + 开新行）；历程 = 锚定章节的事件流；
-- 提案 = AI 提议的待确认变更（payload JSON），确认后才物化进正式表。

CREATE TABLE codex_entity (
    id         TEXT PRIMARY KEY,
    book_id    TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    category   TEXT NOT NULL,
    name       TEXT NOT NULL,
    aliases    TEXT NOT NULL DEFAULT '[]',
    summary    TEXT NOT NULL DEFAULT '',
    status     TEXT NOT NULL DEFAULT 'active',
    is_pinned  INTEGER NOT NULL DEFAULT 0,
    source     TEXT NOT NULL DEFAULT 'manual',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (book_id, name)
);

CREATE INDEX idx_codex_entity_book ON codex_entity (book_id, category);

CREATE TABLE codex_entry (
    id         TEXT PRIMARY KEY,
    book_id    TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    entity_id  TEXT REFERENCES codex_entity (id) ON DELETE CASCADE,
    kind       TEXT NOT NULL DEFAULT 'profile',
    title      TEXT NOT NULL,
    content    TEXT NOT NULL DEFAULT '',
    is_pinned  INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_codex_entry_book ON codex_entry (book_id);
CREATE INDEX idx_codex_entry_entity ON codex_entry (entity_id);

CREATE TABLE codex_relation (
    id           TEXT PRIMARY KEY,
    book_id      TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    from_id      TEXT NOT NULL REFERENCES codex_entity (id) ON DELETE CASCADE,
    to_id        TEXT NOT NULL REFERENCES codex_entity (id) ON DELETE CASCADE,
    relation     TEXT NOT NULL,
    kind         TEXT NOT NULL DEFAULT 'social',
    note         TEXT NOT NULL DEFAULT '',
    from_chapter INTEGER NOT NULL DEFAULT 0,
    to_chapter   INTEGER,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);

CREATE INDEX idx_codex_relation_book ON codex_relation (book_id);

CREATE TABLE codex_event (
    id            TEXT PRIMARY KEY,
    book_id       TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    entity_id     TEXT NOT NULL REFERENCES codex_entity (id) ON DELETE CASCADE,
    kind          TEXT NOT NULL,
    title         TEXT NOT NULL,
    detail        TEXT NOT NULL DEFAULT '',
    chapter_index INTEGER,
    story_time    TEXT NOT NULL DEFAULT '',
    importance    INTEGER NOT NULL DEFAULT 0,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

CREATE INDEX idx_codex_event_entity ON codex_event (entity_id, chapter_index);
CREATE INDEX idx_codex_event_book ON codex_event (book_id, chapter_index);

CREATE TABLE codex_proposal (
    id           TEXT PRIMARY KEY,
    book_id      TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    payload      TEXT NOT NULL,
    evidence     TEXT NOT NULL DEFAULT '',
    duplicate_of TEXT,
    status       TEXT NOT NULL DEFAULT 'pending',
    source       TEXT NOT NULL DEFAULT 'extract',
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);

CREATE INDEX idx_codex_proposal_book ON codex_proposal (book_id, status);
