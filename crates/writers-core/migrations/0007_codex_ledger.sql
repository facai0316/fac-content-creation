-- 0007_codex_ledger：ADR 0005 账本化设定集。
-- 条目拆为原子事实（codex_fact），新增状态账（codex_state）、剧情线账（codex_thread）、
-- 时间线账（codex_timeline）、知情账（codex_knowledge）、章摘要（codex_chapter_summary）、
-- 作战图（codex_volume_plan / codex_chapter_plan）与文风（codex_style_profile / codex_style_sample）。
-- 所有区间列引用 chapter(id)，插入章节后区间跟随章节顺序而非章号。

-- ---------- 实体加列 ----------

ALTER TABLE codex_entity ADD COLUMN bio TEXT NOT NULL DEFAULT '';
ALTER TABLE codex_entity ADD COLUMN image_ref TEXT;
ALTER TABLE codex_entity ADD COLUMN prototype TEXT NOT NULL DEFAULT '';
ALTER TABLE codex_entity ADD COLUMN faction_id TEXT REFERENCES codex_entity (id) ON DELETE SET NULL;
ALTER TABLE codex_entity ADD COLUMN locked_fields TEXT NOT NULL DEFAULT '[]';
ALTER TABLE codex_entity ADD COLUMN last_chapter INTEGER;

-- ---------- 别名 ----------

CREATE TABLE codex_alias (
    id         TEXT PRIMARY KEY,
    book_id    TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    entity_id  TEXT NOT NULL REFERENCES codex_entity (id) ON DELETE CASCADE,
    alias      TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE (book_id, alias)
);

CREATE INDEX idx_codex_alias_entity ON codex_alias (book_id, entity_id);

-- ---------- 事实账 ----------

CREATE TABLE codex_fact (
    id                TEXT PRIMARY KEY,
    book_id           TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    entity_id         TEXT REFERENCES codex_entity (id) ON DELETE CASCADE,
    text              TEXT NOT NULL,
    facet             TEXT NOT NULL DEFAULT 'detail',
    slot              TEXT,
    limits            TEXT,
    from_chapter_id   TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    to_chapter_id     TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    source_chapter_id TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    evidence          TEXT NOT NULL DEFAULT '',
    origin            TEXT NOT NULL DEFAULT 'manual',
    locked            INTEGER NOT NULL DEFAULT 0,
    is_pinned         INTEGER NOT NULL DEFAULT 0,
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);

CREATE INDEX idx_codex_fact_book ON codex_fact (book_id);
CREATE INDEX idx_codex_fact_entity ON codex_fact (entity_id);
CREATE INDEX idx_codex_fact_slot ON codex_fact (book_id, slot);

-- ---------- 状态账 ----------

CREATE TABLE codex_state (
    id              TEXT PRIMARY KEY,
    book_id         TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    entity_id       TEXT NOT NULL REFERENCES codex_entity (id) ON DELETE CASCADE,
    key             TEXT NOT NULL,
    value           TEXT NOT NULL DEFAULT '',
    from_chapter_id TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    to_chapter_id   TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    evidence        TEXT NOT NULL DEFAULT '',
    origin          TEXT NOT NULL DEFAULT 'manual',
    locked          INTEGER NOT NULL DEFAULT 0,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

CREATE INDEX idx_codex_state_entity_key ON codex_state (book_id, entity_id, key);

-- ---------- 关系加列 ----------

ALTER TABLE codex_relation ADD COLUMN from_chapter_id TEXT REFERENCES chapter (id) ON DELETE SET NULL;
ALTER TABLE codex_relation ADD COLUMN to_chapter_id TEXT REFERENCES chapter (id) ON DELETE SET NULL;
ALTER TABLE codex_relation ADD COLUMN is_secret INTEGER NOT NULL DEFAULT 0;
ALTER TABLE codex_relation ADD COLUMN evidence TEXT NOT NULL DEFAULT '';
ALTER TABLE codex_relation ADD COLUMN locked INTEGER NOT NULL DEFAULT 0;

-- ---------- 剧情线账 ----------

CREATE TABLE codex_thread (
    id                   TEXT PRIMARY KEY,
    book_id              TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    kind                 TEXT NOT NULL DEFAULT 'hook',
    title                TEXT NOT NULL,
    summary              TEXT NOT NULL DEFAULT '',
    parties              TEXT NOT NULL DEFAULT '[]',
    planted_chapter_id   TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    due_chapter_id       TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    status               TEXT NOT NULL DEFAULT 'open',
    last_beat_chapter_id TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    delivered_chapter_id TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    beats                TEXT NOT NULL DEFAULT '[]',
    created_at           TEXT NOT NULL,
    updated_at           TEXT NOT NULL
);

CREATE INDEX idx_codex_thread_book_status ON codex_thread (book_id, status);

-- ---------- 时间线账 ----------

CREATE TABLE codex_timeline (
    chapter_id TEXT PRIMARY KEY REFERENCES chapter (id) ON DELETE CASCADE,
    book_id    TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    story_time TEXT NOT NULL DEFAULT '',
    events     TEXT NOT NULL DEFAULT '[]',
    outcome    TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

-- ---------- 知情账 ----------

CREATE TABLE codex_knowledge (
    id                 TEXT PRIMARY KEY,
    book_id            TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    knower_id          TEXT NOT NULL REFERENCES codex_entity (id) ON DELETE CASCADE,
    target_type        TEXT NOT NULL,
    target_id          TEXT NOT NULL,
    learned_chapter_id TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    how                TEXT NOT NULL DEFAULT 'seen',
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL,
    UNIQUE (knower_id, target_type, target_id, learned_chapter_id)
);

-- ---------- 章摘要 ----------

CREATE TABLE codex_chapter_summary (
    chapter_id      TEXT PRIMARY KEY REFERENCES chapter (id) ON DELETE CASCADE,
    book_id         TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    summary         TEXT NOT NULL DEFAULT '',
    ending_mood     TEXT NOT NULL DEFAULT '',
    threads_touched TEXT NOT NULL DEFAULT '[]',
    updated_at      TEXT NOT NULL
);

-- ---------- 作战图 ----------

CREATE TABLE codex_volume_plan (
    id              TEXT PRIMARY KEY,
    book_id         TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    title           TEXT NOT NULL,
    from_chapter_id TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    to_chapter_id   TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    goal            TEXT NOT NULL DEFAULT '',
    planned_ending  TEXT NOT NULL DEFAULT '',
    tone            TEXT NOT NULL DEFAULT '',
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

CREATE TABLE codex_chapter_plan (
    chapter_id  TEXT PRIMARY KEY REFERENCES chapter (id) ON DELETE CASCADE,
    book_id     TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    intent      TEXT NOT NULL DEFAULT '',
    goal        TEXT NOT NULL DEFAULT '',
    "cast"      TEXT NOT NULL DEFAULT '[]',
    location_id TEXT REFERENCES codex_entity (id) ON DELETE SET NULL,
    threads     TEXT NOT NULL DEFAULT '[]',
    ending_mood TEXT NOT NULL DEFAULT '',
    conflicts   TEXT NOT NULL DEFAULT '[]',
    updated_at  TEXT NOT NULL
);

-- ---------- 文风 ----------

CREATE TABLE codex_style_profile (
    book_id         TEXT PRIMARY KEY REFERENCES book (id) ON DELETE CASCADE,
    banned_words    TEXT NOT NULL DEFAULT '[]',
    must_keep       TEXT NOT NULL DEFAULT '[]',
    character_voice TEXT NOT NULL DEFAULT '[]',
    updated_at      TEXT NOT NULL
);

CREATE TABLE codex_style_sample (
    id                TEXT PRIMARY KEY,
    book_id           TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    text              TEXT NOT NULL,
    source_chapter_id TEXT REFERENCES chapter (id) ON DELETE SET NULL,
    active            INTEGER NOT NULL DEFAULT 0,
    created_at        TEXT NOT NULL
);

-- ---------- 全局配置与提案去重 ----------

ALTER TABLE book ADD COLUMN codex_options TEXT NOT NULL DEFAULT '{}';
ALTER TABLE codex_proposal ADD COLUMN dedup_key TEXT;

CREATE INDEX idx_codex_proposal_dedup ON codex_proposal (book_id, dedup_key, status);

-- ---------- 数据搬迁 ----------

-- 实体名进别名表（检索与正文实体识别使用；别名 id 用确定性前缀，便于随实体改名更新）。
INSERT INTO codex_alias (id, book_id, entity_id, alias, created_at)
SELECT 'alias_' || id, book_id, id, name, created_at
FROM codex_entity;

-- 条目到事实：实体条目（profile / rule / note）+ 全书级钉选条目（排除文风类）。
-- facet 映射：rule 对应 rule，其余对应 detail。
-- 章号换章节 id：order_index + 1 等于章号；起点找不到记空（从头生效），
-- 终点找不到记该书最后一章；终点为空表示一直生效，保持为空。
INSERT INTO codex_fact (id, book_id, entity_id, text, facet, slot, limits,
                        from_chapter_id, to_chapter_id, source_chapter_id,
                        evidence, origin, locked, is_pinned, created_at, updated_at)
SELECT 'fact_' || e.id,
       e.book_id,
       e.entity_id,
       e.content,
       CASE e.kind WHEN 'rule' THEN 'rule' ELSE 'detail' END,
       NULL,
       NULL,
       fc.id,
       CASE WHEN e.to_chapter IS NULL THEN NULL ELSE COALESCE(tc.id, lc.id) END,
       NULL,
       '',
       'manual',
       0,
       e.is_pinned,
       e.created_at,
       e.updated_at
FROM codex_entry e
LEFT JOIN chapter fc
       ON fc.book_id = e.book_id AND fc.order_index + 1 = e.from_chapter
LEFT JOIN chapter tc
       ON tc.book_id = e.book_id AND tc.order_index + 1 = e.to_chapter
LEFT JOIN chapter lc
       ON lc.book_id = e.book_id
      AND lc.order_index = (SELECT MAX(order_index) FROM chapter WHERE book_id = e.book_id)
WHERE (e.entity_id IS NOT NULL AND e.kind IN ('profile', 'rule', 'note'))
   OR (e.entity_id IS NULL AND e.is_pinned = 1 AND e.kind != 'style');

-- 事件到时间线：按所属章聚合（order_index + 1 = chapter_index），
-- chapter_index 为空的事件不搬迁；story_time 取该章第一条非空事件的时间。
INSERT INTO codex_timeline (chapter_id, book_id, story_time, events, outcome, updated_at)
SELECT c.id,
       c.book_id,
       COALESCE((SELECT e2.story_time
                   FROM codex_event e2
                  WHERE e2.book_id = c.book_id
                    AND e2.chapter_index = c.order_index + 1
                    AND e2.story_time != ''
                  ORDER BY e2.created_at ASC
                  LIMIT 1), ''),
       json_group_array(json_object('id', e.id,
                                    'entity_id', e.entity_id,
                                    'kind', e.kind,
                                    'title', e.title,
                                    'detail', e.detail,
                                    'story_time', e.story_time,
                                    'importance', e.importance)),
       '',
       COALESCE(MAX(e.updated_at), '')
FROM codex_event e
JOIN chapter c ON c.book_id = e.book_id AND c.order_index + 1 = e.chapter_index
GROUP BY c.id;
