//! 同步白名单：每张参与同步的表一条注册。
//!
//! 合并 SQL 全部由这份注册列驱动生成（表名、主键、全列清单、LWW 时间列），
//! 不逐表手写 merge。schema 演进时改这里即可。

pub struct TableSpec {
    pub name: &'static str,
    pub pk: &'static str,
    /// 全列清单（含主键与时间列），驱动 INSERT / UPDATE 的列展开。
    pub columns: &'static [&'static str],
    /// LWW 时间列：绝大多数表是 updated_at；codex_style_sample 无该列，退化为 created_at。
    pub time_column: &'static str,
    /// true = 行冲突弹给用户裁决（仅 chapter / draft）；false = LWW 静默合并。
    pub conflict_to_user: bool,
    /// 冲突清单里的人类可读名列（chapter / draft 取 title），其余表不需要。
    pub label_column: Option<&'static str>,
}

impl TableSpec {
    /// 参与内容差异比对的列：排除主键与时间列（时间列只做 LWW 判定）。
    pub fn content_columns(&self) -> Vec<&'static str> {
        self.columns
            .iter()
            .copied()
            .filter(|column| {
                *column != self.pk && *column != self.time_column && *column != "created_at"
            })
            .collect()
    }
}

pub const BOOK: TableSpec = TableSpec {
    name: "book",
    pk: "id",
    columns: &["id", "title", "subtitle", "synopsis", "status", "codex_options", "created_at", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CHAPTER: TableSpec = TableSpec {
    name: "chapter",
    pk: "id",
    columns: &["id", "book_id", "title", "order_index", "content", "word_count", "status", "created_at", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: true,
    label_column: Some("title"),
};

pub const DRAFT: TableSpec = TableSpec {
    name: "draft",
    pk: "id",
    columns: &["id", "book_id", "title", "content", "created_at", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: true,
    label_column: Some("title"),
};

pub const CODEX_ENTITY: TableSpec = TableSpec {
    name: "codex_entity",
    pk: "id",
    columns: &[
        "id", "book_id", "category", "name", "aliases", "summary", "status", "is_pinned", "source",
        "bio", "image_ref", "prototype", "faction_id", "locked_fields", "last_chapter", "first_chapter",
        "created_at", "updated_at",
    ],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_ENTRY: TableSpec = TableSpec {
    name: "codex_entry",
    pk: "id",
    columns: &["id", "book_id", "entity_id", "kind", "title", "content", "is_pinned", "from_chapter", "to_chapter", "created_at", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_RELATION: TableSpec = TableSpec {
    name: "codex_relation",
    pk: "id",
    columns: &[
        "id", "book_id", "from_id", "to_id", "relation", "kind", "note", "from_chapter", "to_chapter",
        "from_chapter_id", "to_chapter_id", "is_secret", "evidence", "locked", "created_at", "updated_at",
    ],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_EVENT: TableSpec = TableSpec {
    name: "codex_event",
    pk: "id",
    columns: &["id", "book_id", "entity_id", "kind", "title", "detail", "chapter_index", "story_time", "importance", "created_at", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_ALIAS: TableSpec = TableSpec {
    name: "codex_alias",
    pk: "id",
    columns: &["id", "book_id", "entity_id", "alias", "created_at", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_LEDGER: TableSpec = TableSpec {
    name: "codex_ledger",
    pk: "id",
    columns: &["id", "book_id", "chapter_id", "proposal_id", "kind", "summary", "payload", "reverse", "status", "created_at", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_FACT: TableSpec = TableSpec {
    name: "codex_fact",
    pk: "id",
    columns: &[
        "id", "book_id", "entity_id", "text", "facet", "slot", "limits", "from_chapter_id",
        "to_chapter_id", "source_chapter_id", "evidence", "origin", "locked", "is_pinned",
        "created_at", "updated_at",
    ],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_STATE: TableSpec = TableSpec {
    name: "codex_state",
    pk: "id",
    columns: &[
        "id", "book_id", "entity_id", "key", "value", "from_chapter_id", "to_chapter_id",
        "evidence", "origin", "locked", "created_at", "updated_at",
    ],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_THREAD: TableSpec = TableSpec {
    name: "codex_thread",
    pk: "id",
    columns: &[
        "id", "book_id", "kind", "title", "summary", "parties", "planted_chapter_id",
        "due_chapter_id", "status", "last_beat_chapter_id", "delivered_chapter_id", "beats",
        "created_at", "updated_at",
    ],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_TIMELINE: TableSpec = TableSpec {
    name: "codex_timeline",
    pk: "id",
    columns: &["id", "chapter_id", "book_id", "chapter_no", "story_time", "events", "outcome", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_KNOWLEDGE: TableSpec = TableSpec {
    name: "codex_knowledge",
    pk: "id",
    columns: &[
        "id", "book_id", "knower_id", "target_type", "target_id", "learned_chapter_id", "how",
        "created_at", "updated_at",
    ],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_CHAPTER_SUMMARY: TableSpec = TableSpec {
    name: "codex_chapter_summary",
    pk: "chapter_id",
    columns: &["chapter_id", "book_id", "summary", "ending_mood", "threads_touched", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_VOLUME_PLAN: TableSpec = TableSpec {
    name: "codex_volume_plan",
    pk: "id",
    columns: &["id", "book_id", "title", "from_chapter_id", "to_chapter_id", "goal", "planned_ending", "tone", "created_at", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_CHAPTER_PLAN: TableSpec = TableSpec {
    name: "codex_chapter_plan",
    pk: "chapter_id",
    columns: &[
        "chapter_id", "book_id", "intent", "goal", "cast", "location_id", "threads",
        "ending_mood", "conflicts", "beats", "constraints", "updated_at",
    ],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_STYLE_PROFILE: TableSpec = TableSpec {
    name: "codex_style_profile",
    pk: "book_id",
    columns: &["book_id", "banned_words", "must_keep", "character_voice", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CODEX_STYLE_SAMPLE: TableSpec = TableSpec {
    name: "codex_style_sample",
    pk: "id",
    columns: &["id", "book_id", "text", "source_chapter_id", "active", "created_at"],
    time_column: "created_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CHAT_SESSION: TableSpec = TableSpec {
    name: "chat_session",
    pk: "id",
    columns: &["id", "book_id", "chapter_id", "archived_at", "created_at", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const CHAT_MESSAGE: TableSpec = TableSpec {
    name: "chat_message",
    pk: "id",
    columns: &["id", "session_id", "role", "content", "payload", "created_at", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

pub const APP_SETTINGS: TableSpec = TableSpec {
    name: "app_settings",
    pk: "key",
    columns: &["key", "value", "updated_at"],
    time_column: "updated_at",
    conflict_to_user: false,
    label_column: None,
};

/// 合并顺序：外键被引用者在前（book → chapter → 其余），事务内再开 defer_foreign_keys 兜底。
pub const TABLES: &[&TableSpec] = &[
    &BOOK,
    &CHAPTER,
    &DRAFT,
    &CODEX_ENTITY,
    &CODEX_ENTRY,
    &CODEX_RELATION,
    &CODEX_EVENT,
    &CODEX_ALIAS,
    &CODEX_LEDGER,
    &CODEX_FACT,
    &CODEX_STATE,
    &CODEX_THREAD,
    &CODEX_TIMELINE,
    &CODEX_KNOWLEDGE,
    &CODEX_CHAPTER_SUMMARY,
    &CODEX_VOLUME_PLAN,
    &CODEX_CHAPTER_PLAN,
    &CODEX_STYLE_PROFILE,
    &CODEX_STYLE_SAMPLE,
    &CHAT_SESSION,
    &CHAT_MESSAGE,
    &APP_SETTINGS,
];

/// app_settings 特殊：主键是 key，只同步这些 key（composer / thinking 档位，取自 ChatPanel 常量）。
/// UI 偏好（选中书/章节/草稿、主题）与 sync_* 配置 key 均不在清单，不参与同步。
pub const APP_SETTINGS_SYNC_KEYS: &[&str] = &[
    "writers-studio.composerMode",
    "writers-studio.thinkingEffort",
];

/// app_settings 的行是否参与同步。
pub fn app_settings_key_synced(key: &str) -> bool {
    APP_SETTINGS_SYNC_KEYS.contains(&key)
}
