-- 0016_sync_foundation：数据同步底座。
-- chat_session / chat_message 承接原 localStorage 的 AI 对话记录（5MB 上限 + 易丢）；
-- sync_tombstone 由触发器自动记录同步白名单表的删除墓碑；
-- app_settings / codex_alias 补 updated_at 供行级 LWW 合并。

CREATE TABLE chat_session (
    id          TEXT PRIMARY KEY,
    book_id     TEXT NOT NULL REFERENCES book (id) ON DELETE CASCADE,
    chapter_id  TEXT REFERENCES chapter (id) ON DELETE CASCADE,
    archived_at TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE INDEX idx_chat_session_chapter ON chat_session (book_id, chapter_id, archived_at);

CREATE TABLE chat_message (
    id         TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES chat_session (id) ON DELETE CASCADE,
    role       TEXT NOT NULL,
    content    TEXT NOT NULL DEFAULT '',
    payload    TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_chat_message_session ON chat_message (session_id, created_at);

CREATE TABLE sync_tombstone (
    table_name TEXT NOT NULL,
    row_id     TEXT NOT NULL,
    deleted_at TEXT NOT NULL,
    PRIMARY KEY (table_name, row_id)
);

ALTER TABLE app_settings ADD COLUMN updated_at TEXT;
UPDATE app_settings SET updated_at = '';

ALTER TABLE codex_alias ADD COLUMN updated_at TEXT NOT NULL DEFAULT '';

-- ---------- 删除墓碑触发器（同步白名单全部表） ----------
-- 先删同主键旧墓碑再插入：删行重生于其他路径时避免死墓碑堆积。

CREATE TRIGGER trg_book_tombstone AFTER DELETE ON book BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'book' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('book', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_chapter_tombstone AFTER DELETE ON chapter BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'chapter' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('chapter', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_draft_tombstone AFTER DELETE ON draft BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'draft' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('draft', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_entity_tombstone AFTER DELETE ON codex_entity BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_entity' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_entity', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_entry_tombstone AFTER DELETE ON codex_entry BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_entry' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_entry', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_relation_tombstone AFTER DELETE ON codex_relation BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_relation' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_relation', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_event_tombstone AFTER DELETE ON codex_event BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_event' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_event', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_alias_tombstone AFTER DELETE ON codex_alias BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_alias' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_alias', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_ledger_tombstone AFTER DELETE ON codex_ledger BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_ledger' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_ledger', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_fact_tombstone AFTER DELETE ON codex_fact BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_fact' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_fact', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_state_tombstone AFTER DELETE ON codex_state BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_state' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_state', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_thread_tombstone AFTER DELETE ON codex_thread BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_thread' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_thread', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_timeline_tombstone AFTER DELETE ON codex_timeline BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_timeline' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_timeline', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_knowledge_tombstone AFTER DELETE ON codex_knowledge BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_knowledge' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_knowledge', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_chapter_summary_tombstone AFTER DELETE ON codex_chapter_summary BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_chapter_summary' AND row_id = OLD.chapter_id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_chapter_summary', OLD.chapter_id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_volume_plan_tombstone AFTER DELETE ON codex_volume_plan BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_volume_plan' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_volume_plan', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_chapter_plan_tombstone AFTER DELETE ON codex_chapter_plan BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_chapter_plan' AND row_id = OLD.chapter_id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_chapter_plan', OLD.chapter_id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_style_profile_tombstone AFTER DELETE ON codex_style_profile BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_style_profile' AND row_id = OLD.book_id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_style_profile', OLD.book_id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_codex_style_sample_tombstone AFTER DELETE ON codex_style_sample BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'codex_style_sample' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('codex_style_sample', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_app_settings_tombstone AFTER DELETE ON app_settings BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'app_settings' AND row_id = OLD.key;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('app_settings', OLD.key, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_chat_session_tombstone AFTER DELETE ON chat_session BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'chat_session' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('chat_session', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER trg_chat_message_tombstone AFTER DELETE ON chat_message BEGIN
    DELETE FROM sync_tombstone WHERE table_name = 'chat_message' AND row_id = OLD.id;
    INSERT INTO sync_tombstone (table_name, row_id, deleted_at)
    VALUES ('chat_message', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;
