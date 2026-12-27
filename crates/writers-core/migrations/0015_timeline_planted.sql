-- 0015_timeline_planted：时间线支持预埋（章节还不存在时按章号记录）。
-- 旧表以 chapter_id 为主键，写入的章节必须已经存在，作者无法提前为后续章节预埋时间线。
-- 新表改为 id 主键 + 可空的 chapter_id + 章号 chapter_no：chapter_id 为空即预埋行，
-- 对应章节创建并写入时间线时按 (book_id, chapter_no) 合并到该章。
CREATE TABLE codex_timeline_v2 (
    id         TEXT PRIMARY KEY,
    chapter_id TEXT REFERENCES chapter (id) ON DELETE CASCADE,
    book_id    TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    chapter_no INTEGER NOT NULL,
    story_time TEXT NOT NULL DEFAULT '',
    events     TEXT NOT NULL DEFAULT '[]',
    outcome    TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

INSERT INTO codex_timeline_v2 (id, chapter_id, book_id, chapter_no, story_time, events, outcome, updated_at)
SELECT t.chapter_id, t.chapter_id, t.book_id, c.order_index + 1,
       t.story_time, t.events, t.outcome, t.updated_at
  FROM codex_timeline t
  JOIN chapter c ON c.id = t.chapter_id;

DROP TABLE codex_timeline;
ALTER TABLE codex_timeline_v2 RENAME TO codex_timeline;

CREATE INDEX idx_codex_timeline_book_no ON codex_timeline (book_id, chapter_no);
