-- 0009_metrics：实测验证（08 阶段）。
-- codex_maintenance_log 逐章记录作者维护耗时埋点：面板可见期间的累计秒数，
-- 分项 surface：proposal(处理提案) / plan(改作战图) / timeline(核时间线) / style(文风页)。

CREATE TABLE codex_maintenance_log (
    id         TEXT PRIMARY KEY,
    book_id    TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    chapter_id TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    surface    TEXT NOT NULL,
    seconds    INTEGER NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX idx_codex_maintenance_book ON codex_maintenance_log (book_id, created_at);
