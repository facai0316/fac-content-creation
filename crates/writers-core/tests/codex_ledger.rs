//! codex 账本（0007）测试：迁移、存量搬迁、区间有效性、同类替换与写入端校验。

use rusqlite::Connection;
use writers_core::store::chapter::{self, ChapterRecord};
use writers_core::store::codex;
use writers_core::store::migrations::MIGRATIONS;
use writers_core::store::Store;
use writers_core::shared::error::{AppError, AppResult};

fn now() -> String {
    "2026-01-01T00:00:00Z".to_string()
}

/// 手动建到版本 6 的库（测试存量搬迁用）。
fn v6_conn() -> Connection {    let conn = Connection::open_in_memory().expect("内存库");
    for migration in &MIGRATIONS[..6] {
        conn.execute_batch(migration.sql).expect("应用旧迁移");
        conn.execute_batch(&format!("PRAGMA user_version = {}", migration.version))
            .expect("更新版本号");
    }
    conn
}

fn insert_chapter(conn: &Connection, book_id: &str, id: &str, title: &str, order_index: i64) {
    chapter::insert(
        conn,
        &ChapterRecord {
            id: id.to_string(),
            book_id: book_id.to_string(),
            title: title.to_string(),
            order_index,
            content: String::new(),
            word_count: 0,
            status: "draft".to_string(),
            created_at: now(),
            updated_at: now(),
        },
    )
    .expect("建章");
}

fn insert_legacy_entry(
    conn: &Connection,
    id: &str,
    book_id: &str,
    entity_id: Option<&str>,
    kind: &str,
    title: &str,
    content: &str,
    is_pinned: bool,
    from_chapter: i64,
    to_chapter: Option<i64>,
) {
    conn.execute(
        "INSERT INTO codex_entry (id, book_id, entity_id, kind, title, content, is_pinned,
            from_chapter, to_chapter, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
        rusqlite::params![
            id,
            book_id,
            entity_id,
            kind,
            title,
            content,
            is_pinned as i64,
            from_chapter,
            to_chapter,
            now()
        ],
    )
    .expect("建旧条目");
}

#[test]
fn fresh_db_migrates_to_v7() {
    let store = Store::open_in_memory().expect("内存库初始化");
    store
        .with_conn(|conn| {
            let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
            assert!(version >= 7, "新库应迁移到版本 7 及以上（当前 {version}）");
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN (
                       'codex_alias', 'codex_fact', 'codex_state', 'codex_thread',
                       'codex_timeline', 'codex_knowledge', 'codex_chapter_summary',
                       'codex_volume_plan', 'codex_chapter_plan', 'codex_style_profile',
                       'codex_style_sample')",
                    [],
                    |row| row.get(0),
                )?;
            assert_eq!(count, 11, "账本新表应全部创建");
            Ok(())
        })
        .expect("迁移检查");
}

#[test]
fn v6_data_migrates_into_ledger() {
    let conn = v6_conn();
    conn.execute(
        "INSERT INTO book (id, title, created_at, updated_at) VALUES ('b1', '长夜将明', ?1, ?1)",
        rusqlite::params![now()],
    )
    .expect("建书");
    // 5 章：章号 = order_index + 1（1..5）。
    for i in 0..5 {
        insert_chapter(&conn, "b1", &format!("ch{}", i + 1), &format!("第{}章", i + 1), i);
    }
    conn.execute(
        "INSERT INTO codex_entity (id, book_id, category, name, summary, is_pinned, created_at, updated_at)
         VALUES ('e1', 'b1', 'character', '沈砚', '追查青铜钥匙的主角', 1, ?1, ?1)",
        rusqlite::params![now()],
    )
    .expect("建实体");

    // 实体条目：第 3 章到第 10 章生效（第 10 章不存在 → 终点记最后一章 ch5）。
    insert_legacy_entry(&conn, "en1", "b1", Some("e1"), "profile", "佩剑", "沈砚佩一柄青铜短剑", false, 3, Some(10));
    // 全书级钉选条目。
    insert_legacy_entry(&conn, "en2", "b1", None, "note", "世界观", "故事发生在架空王朝大梁", true, 1, None);
    // 文风类条目：不搬迁。
    insert_legacy_entry(&conn, "en3", "b1", Some("e1"), "style", "文风", "冷峻克制，短句为主", false, 1, None);
    // 实体条目但 to_chapter 为空：一直生效。
    insert_legacy_entry(&conn, "en4", "b1", Some("e1"), "note", "习惯", "沈砚思考时会摩挲剑柄", false, 1, None);

    // 事件：第 2 章有两条（含 story_time），无章号的一条不搬迁。
    conn.execute(
        "INSERT INTO codex_event (id, book_id, entity_id, kind, title, detail, chapter_index, story_time, importance, created_at, updated_at)
         VALUES ('ev1', 'b1', 'e1', 'encounter', '雪夜来客', '陈默夜访', 2, '第三日', 1, ?1, ?1)",
        rusqlite::params![now()],
    )
    .expect("建事件1");
    conn.execute(
        "INSERT INTO codex_event (id, book_id, entity_id, kind, title, detail, chapter_index, story_time, importance, created_at, updated_at)
         VALUES ('ev2', 'b1', 'e1', 'discovery', '发现密信', '密信藏在剑鞘', 2, '', 0, ?1, ?1)",
        rusqlite::params![now()],
    )
    .expect("建事件2");
    conn.execute(
        "INSERT INTO codex_event (id, book_id, entity_id, kind, title, detail, chapter_index, story_time, importance, created_at, updated_at)
         VALUES ('ev3', 'b1', 'e1', 'backstory', '灭门', '沈家旧案', NULL, '十年前', 2, ?1, ?1)",
        rusqlite::params![now()],
    )
    .expect("建事件3");

    // 应用 0007。
    let migration = MIGRATIONS.iter().find(|m| m.version == 7).expect("0007");
    conn.execute_batch(migration.sql).expect("应用 0007");
    conn.execute_batch("PRAGMA user_version = 7").expect("版本号");
    // 0007 之后的时间线表结构被 0015 改写，补齐后续迁移后才能用当前 store 函数核对数据。
    for migration in MIGRATIONS.iter().filter(|m| m.version > 7) {
        conn.execute_batch(migration.sql).expect("应用后续迁移");
    }
    conn.execute_batch(&format!("PRAGMA user_version = {}", MIGRATIONS.last().expect("最新迁移").version))
        .expect("版本号");

    // 实体条目成为事实：区间换算成章节 id，找不到终章 → 最后一章 ch5。
    let fact = codex::find_fact(&conn, "fact_en1").expect("查事实").expect("en1 成事实");
    assert_eq!(fact.entity_id.as_deref(), Some("e1"));
    assert_eq!(fact.facet, "detail");
    assert_eq!(fact.from_chapter_id.as_deref(), Some("ch3"));
    assert_eq!(fact.to_chapter_id.as_deref(), Some("ch5"), "终章找不到记最后一章");

    // 全书级钉选条目 → entity_id 为空的事实。
    let book_fact = codex::find_fact(&conn, "fact_en2").expect("查事实").expect("en2 成事实");
    assert!(book_fact.entity_id.is_none());
    assert!(book_fact.is_pinned);

    // to_chapter 为空的实体条目 → 终点仍为空（一直生效）。
    let open_fact = codex::find_fact(&conn, "fact_en4").expect("查事实").expect("en4 成事实");
    assert_eq!(open_fact.from_chapter_id.as_deref(), Some("ch1"));
    assert!(open_fact.to_chapter_id.is_none());

    // 文风类条目留在原表。
    let entries = codex::list_entries(&conn, "b1").expect("查条目");
    assert!(entries.iter().any(|entry| entry.id == "en3" && entry.kind == "style"));

    // 实体名进别名表。
    let aliases = codex::list_aliases(&conn, "b1").expect("查别名");
    assert!(aliases.iter().any(|alias| alias.entity_id == "e1" && alias.alias == "沈砚"));

    // 事件进入时间线：第 2 章聚合一章一行，无章号的不搬迁。
    let timeline = codex::find_timeline(&conn, "ch2").expect("查时间线").expect("ch2 时间线");
    assert_eq!(timeline.story_time, "第三日");
    let events: Vec<serde_json::Value> = serde_json::from_str(&timeline.events).expect("解析事件");
    assert_eq!(events.len(), 2, "第 2 章两条事件聚合");
    let books: Vec<codex::TimelineRecord> = codex::list_timelines(&conn, "b1").expect("全书时间线");
    assert_eq!(books.len(), 1, "只有第 2 章有事件");
}

#[test]
fn fact_interval_follows_chapter_order_after_insert() {
    let store = Store::open_in_memory().expect("内存库初始化");
    store
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO book (id, title, created_at, updated_at) VALUES ('b1', '长夜将明', ?1, ?1)",
                rusqlite::params![now()],
            )?;
            for i in 1..=11 {
                insert_chapter(conn, "b1", &format!("ch{i}"), &format!("第{i}章"), i - 1);
            }
            conn.execute(
                "INSERT INTO codex_entity (id, book_id, category, name, created_at, updated_at)
                 VALUES ('e1', 'b1', 'character', '沈砚', ?1, ?1)",
                rusqlite::params![now()],
            )?;
            let fact = codex::FactRecord {
                id: "f1".to_string(),
                book_id: "b1".to_string(),
                entity_id: Some("e1".to_string()),
                text: "沈砚佩一柄青铜短剑".to_string(),
                facet: "detail".to_string(),
                slot: None,
                limits: None,
                from_chapter_id: Some("ch3".to_string()),
                to_chapter_id: Some("ch10".to_string()),
                source_chapter_id: None,
                evidence: String::new(),
                origin: "manual".to_string(),
                locked: false,
                is_pinned: false,
                created_at: now(),
                updated_at: now(),
            };
            codex::insert_fact(conn, &fact)?;

            // 在第 3 章与第 4 章之间插一章：ch4..ch11 顺序号后移，新章顶到第 3 位。
            conn.execute_batch(
                "UPDATE chapter SET order_index = order_index + 1 WHERE book_id = 'b1' AND order_index >= 3;
                 INSERT INTO chapter (id, book_id, title, order_index, content, word_count, status, created_at, updated_at)
                 VALUES ('ch_new', 'b1', '插入章', 2, '', 0, 'draft', 't', 't');",
            )?;

            // 事实仍在同样的两章之间生效：ch3 仍在第 3 位，ch10 后移到第 11 位。
            assert_eq!(codex::chapter_order(conn, "ch3")?, 3);
            assert_eq!(codex::chapter_order(conn, "ch10")?, 11);
            assert_eq!(codex::chapter_order(conn, "ch_new")?, 3);

            let valid = |chapter_id: &str| -> AppResult<bool> {
                let facts = codex::list_facts_valid_at(conn, "b1", chapter_id)?;
                Ok(facts.iter().any(|record| record.id == "f1"))
            };
            assert!(valid("ch3")?, "第 3 章起仍生效");
            assert!(valid("ch_new")?, "插入的新章（第 3 位）仍生效");
            assert!(valid("ch10")?, "第 10 章仍生效");
            assert!(!valid("ch2")?, "第 2 章之前不生效");
            assert!(!valid("ch11")?, "第 10 章之后不生效");
            Ok(())
        })
        .expect("插章区间测试");
}

#[test]
fn same_key_state_replaces_old_record() {
    let store = Store::open_in_memory().expect("内存库初始化");
    store
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO book (id, title, created_at, updated_at) VALUES ('b1', '长夜将明', ?1, ?1)",
                rusqlite::params![now()],
            )?;
            insert_chapter(conn, "b1", "ch1", "第一章", 0);
            insert_chapter(conn, "b1", "ch2", "第二章", 1);
            insert_chapter(conn, "b1", "ch3", "第三章", 2);
            conn.execute(
                "INSERT INTO codex_entity (id, book_id, category, name, created_at, updated_at)
                 VALUES ('e1', 'b1', 'character', '沈砚', ?1, ?1)",
                rusqlite::params![now()],
            )?;

            let make = |id: &str, value: &str, from: &str| codex::StateRecord {
                id: id.to_string(),
                book_id: "b1".to_string(),
                entity_id: "e1".to_string(),
                key: "location".to_string(),
                value: value.to_string(),
                from_chapter_id: Some(from.to_string()),
                to_chapter_id: None,
                evidence: String::new(),
                origin: "manual".to_string(),
                locked: false,
                created_at: now(),
                updated_at: now(),
            };
            codex::insert_state(conn, &make("s1", "客栈", "ch1"))?;
            codex::insert_state(conn, &make("s2", "荒宅", "ch2"))?;

            // 旧记录关在当前章前一章（ch1），当前章起不再生效。
            let old = codex::find_state(conn, "s1")?.expect("旧记录");
            assert_eq!(old.to_chapter_id.as_deref(), Some("ch1"));
            let at = |chapter_id: &str| -> AppResult<Vec<String>> {
                Ok(codex::list_states_valid_at(conn, "b1", chapter_id)?
                    .into_iter()
                    .map(|record| record.id)
                    .collect())
            };
            let ch1_valid = at("ch1")?;
            assert!(ch1_valid.contains(&"s1".to_string()));
            assert!(!ch1_valid.contains(&"s2".to_string()));
            let ch2_valid = at("ch2")?;
            assert!(ch2_valid.contains(&"s2".to_string()));
            assert!(!ch2_valid.contains(&"s1".to_string()), "当前章起旧记录不再生效");
            Ok(())
        })
        .expect("状态同类替换测试");
}

#[test]
fn first_chapter_replacement_takes_latest_from_on_read() {
    let store = Store::open_in_memory().expect("内存库初始化");
    store
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO book (id, title, created_at, updated_at) VALUES ('b1', '长夜将明', ?1, ?1)",
                rusqlite::params![now()],
            )?;
            insert_chapter(conn, "b1", "ch1", "第一章", 0);
            conn.execute(
                "INSERT INTO codex_entity (id, book_id, category, name, created_at, updated_at)
                 VALUES ('e1', 'b1', 'character', '沈砚', ?1, ?1)",
                rusqlite::params![now()],
            )?;

            // 旧记录从头生效（起点为空），新记录在第一章写入。
            conn.execute(
                "INSERT INTO codex_state (id, book_id, entity_id, key, value, from_chapter_id, created_at, updated_at)
                 VALUES ('s1', 'b1', 'e1', 'location', '客栈', NULL, ?1, ?1)",
                rusqlite::params![now()],
            )?;
            let new_state = codex::StateRecord {
                id: "s2".to_string(),
                book_id: "b1".to_string(),
                entity_id: "e1".to_string(),
                key: "location".to_string(),
                value: "荒宅".to_string(),
                from_chapter_id: Some("ch1".to_string()),
                to_chapter_id: None,
                evidence: String::new(),
                origin: "manual".to_string(),
                locked: false,
                created_at: now(),
                updated_at: now(),
            };
            codex::insert_state(conn, &new_state)?;

            // 第一章没有前一章：旧记录关在当前章，读取时取 from 顺序号最大的那条（s2）。
            let old = codex::find_state(conn, "s1")?.expect("旧记录");
            assert_eq!(old.to_chapter_id.as_deref(), Some("ch1"));
            let valid = codex::list_states_valid_at(conn, "b1", "ch1")?;
            assert_eq!(valid.len(), 1);
            assert_eq!(valid[0].id, "s2");
            assert_eq!(valid[0].value, "荒宅");
            Ok(())
        })
        .expect("首章同类替换测试");
}

#[test]
fn fact_slot_replacement_and_unslotted_coexist() {
    let store = Store::open_in_memory().expect("内存库初始化");
    store
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO book (id, title, created_at, updated_at) VALUES ('b1', '长夜将明', ?1, ?1)",
                rusqlite::params![now()],
            )?;
            insert_chapter(conn, "b1", "ch1", "第一章", 0);
            insert_chapter(conn, "b1", "ch2", "第二章", 1);
            conn.execute(
                "INSERT INTO codex_entity (id, book_id, category, name, created_at, updated_at)
                 VALUES ('e1', 'b1', 'character', '沈砚', ?1, ?1)",
                rusqlite::params![now()],
            )?;

            let make = |id: &str, text: &str, slot: Option<&str>, from: Option<&str>| codex::FactRecord {
                id: id.to_string(),
                book_id: "b1".to_string(),
                entity_id: Some("e1".to_string()),
                text: text.to_string(),
                facet: "detail".to_string(),
                slot: slot.map(|value| value.to_string()),
                limits: None,
                from_chapter_id: from.map(|value| value.to_string()),
                to_chapter_id: None,
                source_chapter_id: None,
                evidence: String::new(),
                origin: "manual".to_string(),
                locked: false,
                is_pinned: false,
                created_at: now(),
                updated_at: now(),
            };
            // 同 slot 替换。
            codex::insert_fact(conn, &make("f1", "佩青铜短剑", Some("weapon"), Some("ch1")))?;
            codex::insert_fact(conn, &make("f2", "换了一柄长刀", Some("weapon"), Some("ch2")))?;
            // slot 为空不替换：两条共存。
            codex::insert_fact(conn, &make("f3", "惯用左手", None, Some("ch1")))?;
            codex::insert_fact(conn, &make("f4", "眼神锐利", None, Some("ch1")))?;

            let old = codex::find_fact(conn, "f1")?.expect("旧武器");
            assert_eq!(old.to_chapter_id.as_deref(), Some("ch1"));
            let ch1 = codex::list_facts_valid_at(conn, "b1", "ch1")?;
            let ch1_ids: Vec<&str> = ch1.iter().map(|record| record.id.as_str()).collect();
            assert!(ch1_ids.contains(&"f1") && !ch1_ids.contains(&"f2"));
            let ch2 = codex::list_facts_valid_at(conn, "b1", "ch2")?;
            let ch2_ids: Vec<&str> = ch2.iter().map(|record| record.id.as_str()).collect();
            assert!(ch2_ids.contains(&"f2") && !ch2_ids.contains(&"f1"));
            assert!(ch2_ids.contains(&"f3") && ch2_ids.contains(&"f4"), "无 slot 事实共存");
            Ok(())
        })
        .expect("事实 slot 替换测试");
}

#[test]
fn write_validations_reject_oversized_or_duplicate_records() {
    let store = Store::open_in_memory().expect("内存库初始化");
    store
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO book (id, title, created_at, updated_at) VALUES ('b1', '长夜将明', ?1, ?1)",
                rusqlite::params![now()],
            )?;
            insert_chapter(conn, "b1", "ch1", "第一章", 0);
            conn.execute(
                "INSERT INTO codex_entity (id, book_id, category, name, created_at, updated_at)
                 VALUES ('e1', 'b1', 'character', '沈砚', ?1, ?1)",
                rusqlite::params![now()],
            )?;

            let make = |id: &str, facet: &str, text: String| codex::FactRecord {
                id: id.to_string(),
                book_id: "b1".to_string(),
                entity_id: Some("e1".to_string()),
                text,
                facet: facet.to_string(),
                slot: None,
                limits: None,
                from_chapter_id: None,
                to_chapter_id: None,
                source_chapter_id: None,
                evidence: String::new(),
                origin: "manual".to_string(),
                locked: false,
                is_pinned: false,
                created_at: now(),
                updated_at: now(),
            };

            // 普通事实 201 字拒绝。
            let err = codex::insert_fact(conn, &make("f1", "detail", "字".repeat(201)))
                .expect_err("201 字普通事实应被拒绝");
            assert!(matches!(err, AppError::Validation(_)));
            // 规则类 300 字通过、401 字拒绝。
            codex::insert_fact(conn, &make("f2", "rule", "规".repeat(300))).expect("300 字规则类通过");
            let err = codex::insert_fact(conn, &make("f3", "rule", "规".repeat(401)))
                .expect_err("401 字规则类应被拒绝");
            assert!(matches!(err, AppError::Validation(_)));

            // 实体简介 101 字拒绝、100 字通过（走 store 写入口触发校验）。
            let make_entity = |id: &str, name: &str, summary: String| codex::EntityRecord {
                id: id.to_string(),
                book_id: "b1".to_string(),
                category: "character".to_string(),
                name: name.to_string(),
                aliases: "[]".to_string(),
                summary,
                status: "active".to_string(),
                is_pinned: false,
                source: "manual".to_string(),
                bio: String::new(),
                image_ref: None,
                prototype: String::new(),
                faction_id: None,
                locked_fields: "[]".to_string(),
                last_chapter: None,
                first_chapter: None,
                created_at: now(),
                updated_at: now(),
            };
            let err = codex::insert_entity(conn, &make_entity("e2", "陈默", "默".repeat(101)))
                .expect_err("101 字简介应被拒绝");
            assert!(matches!(err, AppError::Validation(_)));
            codex::insert_entity(conn, &make_entity("e3", "陈默", "默".repeat(100)))
                .expect("100 字简介通过");

            // 章摘要 801 字拒绝。
            let err = codex::upsert_chapter_summary(
                conn,
                &codex::ChapterSummaryRecord {
                    chapter_id: "ch1".to_string(),
                    book_id: "b1".to_string(),
                    summary: "摘".repeat(801),
                    ending_mood: String::new(),
                    threads_touched: "[]".to_string(),
                    updated_at: now(),
                },
            )
            .expect_err("801 字章摘要应被拒绝");
            assert!(matches!(err, AppError::Validation(_)));

            // 别名：空值拒绝，重复登记报唯一约束错误。
            let err = codex::insert_alias(
                conn,
                &codex::AliasRecord {
                    id: "a0".to_string(),
                    book_id: "b1".to_string(),
                    entity_id: "e1".to_string(),
                    alias: "  ".to_string(),
                    created_at: now(),
                    updated_at: now(),
                },
            )
            .expect_err("空别名应被拒绝");
            assert!(matches!(err, AppError::Validation(_)));
            codex::insert_alias(
                conn,
                &codex::AliasRecord {
                    id: "a1".to_string(),
                    book_id: "b1".to_string(),
                    entity_id: "e1".to_string(),
                    alias: "沈先生".to_string(),
                    created_at: now(),
                    updated_at: now(),
                },
            )
            .expect("首个别名登记成功");
            let err = codex::insert_alias(
                conn,
                &codex::AliasRecord {
                    id: "a2".to_string(),
                    book_id: "b1".to_string(),
                    entity_id: "e3".to_string(),
                    alias: "沈先生".to_string(),
                    created_at: now(),
                    updated_at: now(),
                },
            )
            .expect_err("同一本书重复别名应报唯一约束错误");
            assert!(matches!(err, AppError::Database(_)));

            // 样章：301 字拒绝；启用第二段时自动停用第一段（每本书最多 1 段）。
            let sample = |id: &str, active: bool| codex::StyleSampleRecord {
                id: id.to_string(),
                book_id: "b1".to_string(),
                text: "样".repeat(100),
                source_chapter_id: None,
                active,
                created_at: now(),
            };
            let err = codex::insert_style_sample(
                conn,
                &codex::StyleSampleRecord {
                    text: "样".repeat(801),
                    ..sample("s0", false)
                },
            )
            .expect_err("801 字样章应被拒绝");
            assert!(matches!(err, AppError::Validation(_)));
            codex::insert_style_sample(conn, &sample("s1", true))?;
            codex::insert_style_sample(conn, &sample("s2", true))?;
            let s1 = codex::find_style_sample(conn, "s1")?.expect("样章1");
            assert!(!s1.active, "启用新样章后旧的应自动停用");
            let s2 = codex::find_style_sample(conn, "s2")?.expect("样章2");
            assert!(s2.active);

            // 钉住的事实最多 6 条。
            for i in 0..6 {
                let mut fact = make(&format!("p{i}"), "detail", format!("钉住事实{i}"));
                fact.is_pinned = true;
                codex::insert_fact(conn, &fact).expect("第 6 条内钉住成功");
            }
            let mut fact = make("p6", "detail", "第七条钉住事实".to_string());
            fact.is_pinned = true;
            let err = codex::insert_fact(conn, &fact).expect_err("第 7 条钉住应被拒绝");
            assert!(matches!(err, AppError::Validation(_)));
            Ok(())
        })
        .expect("写入端校验测试");
}

#[test]
fn delete_entity_cascades_and_cleans_references() {
    let store = Store::open_in_memory().expect("内存库初始化");
    store
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO book (id, title, created_at, updated_at) VALUES ('b1', '长夜将明', ?1, ?1)",
                rusqlite::params![now()],
            )?;
            insert_chapter(conn, "b1", "ch1", "第一章", 0);
            conn.execute(
                "INSERT INTO codex_entity (id, book_id, category, name, created_at, updated_at)
                 VALUES ('e1', 'b1', 'character', '沈砚', ?1, ?1)",
                rusqlite::params![now()],
            )?;
            conn.execute(
                "INSERT INTO codex_fact (id, book_id, entity_id, text, created_at, updated_at)
                 VALUES ('f1', 'b1', 'e1', '佩剑', ?1, ?1)",
                rusqlite::params![now()],
            )?;
            conn.execute(
                "INSERT INTO codex_state (id, book_id, entity_id, key, value, created_at, updated_at)
                 VALUES ('st1', 'b1', 'e1', 'location', '客栈', ?1, ?1)",
                rusqlite::params![now()],
            )?;
            codex::insert_alias(
                conn,
                &codex::AliasRecord {
                    id: "a1".to_string(),
                    book_id: "b1".to_string(),
                    entity_id: "e1".to_string(),
                    alias: "沈先生".to_string(),
                    created_at: now(),
                    updated_at: now(),
                },
            )?;
            codex::upsert_chapter_plan(
                conn,
                &codex::ChapterPlanRecord {
                    chapter_id: "ch1".to_string(),
                    book_id: "b1".to_string(),
                    intent: String::new(),
                    goal: String::new(),
                    cast: serde_json::json!(["e1", "e2"]).to_string(),
                    location_id: Some("e1".to_string()),
                    threads: "[]".to_string(),
                    ending_mood: String::new(),
                    conflicts: "[]".to_string(),
                    beats: "[]".to_string(),
                    constraints: "[]".to_string(),
                    updated_at: now(),
                },
            )?;
            codex::insert_thread(
                conn,
                &codex::ThreadRecord {
                    id: "t1".to_string(),
                    book_id: "b1".to_string(),
                    kind: "hook".to_string(),
                    title: "神秘来信".to_string(),
                    summary: String::new(),
                    parties: serde_json::json!(["e1", "e2"]).to_string(),
                    planted_chapter_id: Some("ch1".to_string()),
                    due_chapter_id: None,
                    status: "open".to_string(),
                    last_beat_chapter_id: None,
                    delivered_chapter_id: None,
                    beats: "[]".to_string(),
                    created_at: now(),
                    updated_at: now(),
                },
            )?;

            assert_eq!(codex::delete_entity(conn, "e1")?, 1);

            let count = |table: &str, filter: &str| -> AppResult<i64> {
                Ok(conn.query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE {filter}"),
                    [],
                    |row| row.get(0),
                )?)
            };
            assert_eq!(count("codex_fact", "entity_id = 'e1'")?, 0, "事实级联删除");
            assert_eq!(count("codex_state", "entity_id = 'e1'")?, 0, "状态级联删除");
            assert_eq!(count("codex_alias", "entity_id = 'e1'")?, 0, "别名级联删除");

            let plan = codex::find_chapter_plan(conn, "ch1")?.expect("章规划");
            let cast: Vec<String> = serde_json::from_str(&plan.cast).expect("解析 cast");
            assert!(!cast.contains(&"e1".to_string()), "作战图 cast 引用摘除");
            assert!(cast.contains(&"e2".to_string()));
            assert!(plan.location_id.is_none(), "地点引用置空");

            let thread = codex::find_thread(conn, "t1")?.expect("剧情线");
            let parties: Vec<String> = serde_json::from_str(&thread.parties).expect("解析 parties");
            assert!(!parties.contains(&"e1".to_string()), "剧情线 parties 引用摘除");
            assert!(parties.contains(&"e2".to_string()));
            Ok(())
        })
        .expect("删除实体级联测试");
}

#[test]
fn store_opens_with_v7() {
    // Store::open_in_memory 走 migrations::migrate，应至少应用 0007。
    let store = Store::open_in_memory().expect("内存库初始化");
    let version = store
        .with_conn(|conn| {
            let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
            Ok(version)
        })
        .expect("迁移");
    assert!(version >= 7, "版本应不低于 7（当前 {version}）");
}
