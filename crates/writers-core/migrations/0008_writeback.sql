-- 0008_writeback：写作循环（05 阶段）。
-- codex_ledger 记录自动入账（收件箱）：每条入账带反向操作 JSON，支持按条/按章撤销。
-- codex_entity 补 first_chapter（新实体入账时与 last_chapter 一起记为来源章顺序号）。

CREATE TABLE codex_ledger (
    id          TEXT PRIMARY KEY,
    book_id     TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    chapter_id  TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    proposal_id TEXT,
    kind        TEXT NOT NULL,
    summary     TEXT NOT NULL DEFAULT '',
    payload     TEXT NOT NULL DEFAULT '',
    reverse     TEXT NOT NULL DEFAULT '[]',
    status      TEXT NOT NULL DEFAULT 'posted',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE INDEX idx_codex_ledger_book ON codex_ledger (book_id, status, created_at);
CREATE INDEX idx_codex_ledger_chapter ON codex_ledger (book_id, chapter_id);

ALTER TABLE codex_entity ADD COLUMN first_chapter INTEGER;
