-- 0012_prose_pipeline：作战卡节拍与禁令（ADR 0007），流水线运行表 prose_runs。
-- beats / constraints 以 JSON 文本落库，解析在调用方完成。

ALTER TABLE codex_chapter_plan ADD COLUMN beats TEXT NOT NULL DEFAULT '[]';
ALTER TABLE codex_chapter_plan ADD COLUMN "constraints" TEXT NOT NULL DEFAULT '[]';

CREATE TABLE prose_runs (
    id TEXT PRIMARY KEY,
    book_id TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    chapter_id TEXT NOT NULL REFERENCES chapter (id) ON DELETE CASCADE,
    tier TEXT NOT NULL,
    state TEXT NOT NULL,
    beat_index INTEGER NOT NULL DEFAULT 0,
    card_snapshot TEXT NOT NULL DEFAULT '{}',
    sample_text TEXT,
    last_inserted_text TEXT,
    log TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_prose_runs_chapter ON prose_runs (chapter_id);
