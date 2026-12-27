//! 正文流水线（01 阶段）测试：迁移 0012、作战卡节拍与禁令的产出与校验。

use rusqlite::Connection;
use writers_core::commands::codex::writeback::build_chapter_plan_from_output;
use writers_core::commands::AppContext;
use writers_core::shared::dto::*;
use writers_core::shared::error::AppError;
use writers_core::store::codex;
use writers_core::store::migrations;
use writers_core::store::Store;

fn now() -> &'static str {
    "2026-01-01T00:00:00Z"
}

fn ctx_in_memory() -> AppContext {
    AppContext::from_parts(
        Store::open_in_memory().expect("内存库初始化"),
        std::sync::Arc::new(writers_core::llm::secrets::MemorySecretStore::default()),
        std::env::temp_dir(),
    )
}

/// 建书 + 1 章 + 主角实体；返回 (ctx, book_id, ch1_id, entity_id)。
fn fixture() -> (AppContext, String, String, String) {
    let ctx = ctx_in_memory();
    let book = ctx
        .create_book(BookInput {
            id: None,
            title: "长夜将明".to_string(),
            subtitle: None,
            synopsis: None,
        })
        .expect("建书");
    ctx.create_chapter(&book.id, Some("第1章".to_string()))
        .expect("建章");
    let ch1 = ctx
        .chapters(&book.id)
        .expect("列章")
        .into_iter()
        .next()
        .expect("第 1 章");
    let entity = ctx
        .save_codex_entity(
            &book.id,
            CodexEntityInput {
                id: None,
                category: "character".to_string(),
                name: "沈砚".to_string(),
                aliases: vec![],
                summary: Some("追查青铜钥匙的主角".to_string()),
                status: None,
                is_pinned: false,
                bio: None,
                image_ref: None,
                prototype: None,
                faction_id: None,
                locked_fields: None,
                last_chapter: None,
            },
        )
        .expect("建实体");
    (ctx, book.id, ch1.id, entity.id)
}

// ---------- 迁移 0012 ----------

#[test]
fn migration_12_adds_beats_constraints_and_prose_runs() {
    // 先把库迁到版本 11，插入一条旧结构的作战卡，再迁到 12。
    let mut conn = Connection::open_in_memory().expect("内存连接");
    for migration in migrations::MIGRATIONS.iter().filter(|m| m.version <= 11) {
        conn.execute_batch(migration.sql).expect("应用旧迁移");
        conn.execute_batch(&format!("PRAGMA user_version = {}", migration.version))
            .expect("登记版本");
    }
    conn.execute(
        "INSERT INTO book (id, title, created_at, updated_at) VALUES ('b1', '长夜将明', ?1, ?1)",
        [now()],
    )
    .expect("建书");
    conn.execute(
        "INSERT INTO chapter (id, book_id, title, created_at, updated_at) VALUES ('ch1', 'b1', '第一章', ?1, ?1)",
        [now()],
    )
    .expect("建章");
    conn.execute(
        "INSERT INTO codex_chapter_plan (chapter_id, book_id, updated_at) VALUES ('ch1', 'b1', ?1)",
        [now()],
    )
    .expect("建旧作战卡");

    let version = migrations::migrate(&mut conn).expect("迁移到最新版本");
    assert_eq!(version, 15, "0015_timeline_planted 是当前最新迁移");
    // prose_runs 表已建立。
    conn.execute_batch("SELECT COUNT(*) FROM prose_runs")
        .expect("prose_runs 存在");

    // 旧作战卡的 beats 与 constraints 读出来都是空数组。
    let record = codex::find_chapter_plan(&conn, "ch1")
        .expect("查作战卡")
        .expect("作战卡存在");
    assert_eq!(record.beats, "[]");
    assert_eq!(record.constraints, "[]");
    assert!(codex::parse_beats(&record.beats).is_empty());
    assert!(codex::parse_constraints(&record.constraints).is_empty());
}

// ---------- 生成作战卡产出节拍 ----------

#[test]
fn build_plan_parses_beats_and_drops_unknown_cast() {
    let (ctx, book_id, ch1_id, entity_id) = fixture();
    let output = r#"{"goal":"取得短剑","cast":["沈砚"],"location":null,"threads":[],"endingMood":"压抑",
        "beats":[
            {"cast":["沈砚"],"goal":"找到短剑","obstacle":"阁楼尘封","entryState":"站在阁楼口","exitState":"短剑到手"},
            {"cast":["不存在的人"],"goal":"打探消息","obstacle":"无人肯说","entryState":"走进酒肆","exitState":"得知线索"},
            {"cast":["沈砚"],"goal":"离开旧宅","obstacle":"门外有人盯梢","entryState":"握剑在手","exitState":"安全脱身"}
        ],
        "constraints":["不开新剧情线","  不引入新角色  "]}"#;
    let dto = ctx
        .store()
        .with_conn(|conn| {
            build_chapter_plan_from_output(conn, &book_id, &ch1_id, "查明短剑来历", output)
        })
        .expect("生成作战图");

    // 3 拍保留；第 2 拍查无此人的名字被剔除，cast 为空的拍保留。
    assert_eq!(dto.beats.len(), 3);
    assert_eq!(dto.beats[0].cast, vec![entity_id.clone()]);
    assert!(dto.beats[1].cast.is_empty(), "匹配不上的名字剔除");
    assert_eq!(dto.beats[1].goal, "打探消息");
    assert_eq!(dto.beats[0].entry_state, "站在阁楼口");
    assert_eq!(dto.beats[2].exit_state, "安全脱身");

    // conflicts 里有对应的剔除说明。
    let conflicts: Vec<serde_json::Value> = serde_json::from_str(&dto.conflicts).expect("conflicts");
    let messages: Vec<&str> = conflicts
        .iter()
        .filter_map(|value| value.get("message").and_then(serde_json::Value::as_str))
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("第 2 拍") && message.contains("不存在的人")),
        "{messages:?}"
    );

    // 禁令归一：去首尾空白。
    assert_eq!(dto.constraints, vec!["不开新剧情线", "不引入新角色"]);

    // DTO 序列化为 camelCase，前端直接消费。
    let json = serde_json::to_value(&dto).expect("序列化");
    assert_eq!(json["beats"][0]["entryState"], "站在阁楼口");
    assert_eq!(json["beats"][0]["exitState"], "短剑到手");
    assert_eq!(json["beats"][2]["exitState"], "安全脱身");
}

#[test]
fn build_plan_tolerates_missing_beats() {
    let (ctx, book_id, ch1_id, _) = fixture();
    // 模型没输出 beats / constraints：存空数组，不报错。
    let output =
        r#"{"goal":"试探","cast":["沈砚"],"location":null,"threads":[],"endingMood":"平静"}"#;
    let dto = ctx
        .store()
        .with_conn(|conn| {
            build_chapter_plan_from_output(conn, &book_id, &ch1_id, "", output)
        })
        .expect("生成作战图");
    assert!(dto.beats.is_empty());
    assert!(dto.constraints.is_empty());
}

// ---------- 手工保存校验 ----------

#[test]
fn manual_save_rejects_overlong_constraint() {
    let (ctx, book_id, ch1_id, _) = fixture();
    let err = ctx
        .save_codex_chapter_plan(
            &book_id,
            CodexChapterPlanInput {
                chapter_id: ch1_id.clone(),
                intent: None,
                goal: None,
                cast: None,
                location_id: None,
                threads: None,
                ending_mood: None,
                conflicts: None,
                beats: None,
                constraints: Some(vec!["长".repeat(51)]),
            },
        )
        .expect_err("51 字禁令应报校验错误");
    assert!(matches!(err, AppError::Validation(_)));

    // 空白禁令同样拒绝。
    let err = ctx
        .save_codex_chapter_plan(
            &book_id,
            CodexChapterPlanInput {
                chapter_id: ch1_id.clone(),
                intent: None,
                goal: None,
                cast: None,
                location_id: None,
                threads: None,
                ending_mood: None,
                conflicts: None,
                beats: None,
                constraints: Some(vec!["   ".to_string()]),
            },
        )
        .expect_err("空白禁令应报校验错误");
    assert!(matches!(err, AppError::Validation(_)));
}

#[test]
fn manual_save_validates_beats_and_keeps_existing_fields() {
    let (ctx, book_id, ch1_id, entity_id) = fixture();
    let saved = ctx
        .save_codex_chapter_plan(
            &book_id,
            CodexChapterPlanInput {
                chapter_id: ch1_id.clone(),
                intent: None,
                goal: Some("取得短剑".to_string()),
                cast: None,
                location_id: None,
                threads: None,
                ending_mood: None,
                conflicts: None,
                beats: Some(vec![codex::Beat {
                    cast: vec![entity_id.clone(), "ghost".to_string()],
                    goal: "找到短剑".to_string(),
                    obstacle: "尘封".to_string(),
                    entry_state: "进门".to_string(),
                    exit_state: "到手".to_string(),
                }]),
                constraints: Some(vec!["不开新剧情线".to_string()]),
            },
        )
        .expect("保存作战图");
    // 无效实体 id 被剔除，其余字段正常落库。
    assert_eq!(saved.beats.len(), 1);
    assert_eq!(saved.beats[0].cast, vec![entity_id]);
    assert_eq!(saved.constraints, vec!["不开新剧情线"]);
    assert_eq!(saved.goal, "取得短剑");
}

// ---------- 节拍校验直接调用 ----------

#[test]
fn validate_beats_reports_removed_members() {
    let (ctx, book_id, _ch1_id, entity_id) = fixture();
    let beats = vec![
        codex::Beat {
            cast: vec![entity_id.clone()],
            goal: "a".to_string(),
            obstacle: "b".to_string(),
            entry_state: "c".to_string(),
            exit_state: "d".to_string(),
        },
        codex::Beat {
            cast: vec!["ghost".to_string()],
            goal: "e".to_string(),
            obstacle: "f".to_string(),
            entry_state: "g".to_string(),
            exit_state: "h".to_string(),
        },
    ];
    let (validated, conflicts) = ctx
        .store()
        .with_conn(|conn| codex::validate_beats(conn, &book_id, &beats))
        .expect("校验节拍");
    assert_eq!(validated.len(), 2);
    assert_eq!(validated[0].cast, vec![entity_id]);
    assert!(validated[1].cast.is_empty(), "剔除后 cast 为空的拍保留");
    assert_eq!(conflicts.len(), 1);
    assert!(conflicts[0].contains("第 2 拍"), "{conflicts:?}");
    assert!(conflicts[0].contains("不是本书的有效实体"), "{conflicts:?}");
}
