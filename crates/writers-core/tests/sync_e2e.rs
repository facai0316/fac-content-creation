//! 批次 3 端到端验收：真实 sync_server.py（python3 子进程）+ 两个真实文件库模拟两台设备。
//!
//! 覆盖 batch3 T4 七场景：
//! 1. A 写第 5 章、B 写第 6 章 → 双向齐全，幂等无变化
//! 2. 同章双侧都改 → 冲突卡片 → 三种裁决各验一路
//! 3. 删除场景：墓碑同步、远端行消失
//! 4. 快照回滚：远端换回旧快照后能恢复一致
//! 5. 错地址 / 断网 / 错 token：报错清晰不崩溃

use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;

use rusqlite::{params, Connection};
use writers_core::commands::AppContext;
use writers_core::shared::dto::{SyncDecisionAction, SyncDecisionInput, SyncState};
use writers_core::shared::now_iso;

const TOKEN: &str = "e2e-token";
const T0: &str = "2026-01-01T00:00:00Z";

// ---------- 真实 sync_server.py 子进程 ----------

struct RealServer {
    url: String,
    db_path: PathBuf,
    child: Child,
}

impl RealServer {
    fn start() -> RealServer {
        let manifest = env!("CARGO_MANIFEST_DIR");
        let script = Path::new(manifest).join("assets/sync_server.py");
        let port = TcpListener::bind("127.0.0.1:0")
            .expect("占位端口")
            .local_addr()
            .expect("取端口")
            .port();
        let dir = std::env::temp_dir().join(format!("writers-e2e-server-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("建服务器目录");
        let db_path = dir.join("writers.db");
        let child = Command::new("python3")
            .arg(&script)
            .env("SYNC_PORT", port.to_string())
            .env("SYNC_TOKEN", TOKEN)
            .env("SYNC_DB", &db_path)
            .spawn()
            .expect("启动 python3 sync_server.py（需要本机 python3）");
        let server = RealServer {
            url: format!("http://127.0.0.1:{port}/writers.db"),
            db_path,
            child,
        };
        server.wait_ready();
        server
    }

    /// 轮询直到 HTTP 端口可连（python 启动需要一点时间）。
    fn wait_ready(&self) {
        let port: u16 = self
            .url
            .rsplit(':')
            .next()
            .and_then(|part| part.split('/').next())
            .and_then(|port| port.parse().ok())
            .expect("从 url 解析端口");
        for _ in 0..100 {
            if TcpStream::connect_timeout(
                &format!("127.0.0.1:{port}").parse().expect("地址"),
                Duration::from_millis(100),
            )
            .is_ok()
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("sync_server.py 5 秒内未就绪");
    }

    /// 服务器当前库内容落盘后打开查询。
    fn dump(&self) -> Connection {
        assert!(self.db_path.is_file(), "服务器已有库文件");
        Connection::open(&self.db_path).expect("打开服务器库")
    }
}

impl Drop for RealServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---------- 设备（真实文件库，batch1 后 schema 由迁移自动就位） ----------

fn device(tag: &str) -> AppContext {
    let dir = std::env::temp_dir().join(format!("writers-e2e-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("建设备数据目录");
    let ctx = AppContext::new(&dir).expect("初始化设备（迁移自动跑齐）");
    ctx.set_setting("sync_remote_url", Some("PLACEHOLDER"))
        .expect("占位");
    ctx.set_setting("sync_token", Some(TOKEN)).expect("配 token");
    ctx
}

/// 两台设备共有的初始数据：一本书 + 四章（T0，晚于任何编辑的 now 基线逻辑成立）。
fn seed_base(ctx: &AppContext) {
    ctx.store()
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO book (id, title, subtitle, synopsis, status, codex_options, created_at, updated_at)
                 VALUES ('b1', '同步验收书', NULL, NULL, 'draft', '{}', ?1, ?1)",
                params![T0],
            )?;
            for (index, (id, title)) in [
                ("c1", "第一章"),
                ("c2", "第二章"),
                ("c3", "第三章"),
                ("c4", "第四章"),
            ]
            .into_iter()
            .enumerate()
            {
                conn.execute(
                    "INSERT INTO chapter (id, book_id, title, order_index, content, word_count, status, created_at, updated_at)
                     VALUES (?1, 'b1', ?2, ?3, ?4, ?5, 'draft', ?6, ?6)",
                    params![id, title, index as i64, format!("{title}的旧内容"), 8, T0],
                )?;
            }
            Ok(())
        })
        .expect("播种基础数据");
}

fn insert_chapter(ctx: &AppContext, id: &str, title: &str) {
    ctx.store()
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO chapter (id, book_id, title, order_index, content, word_count, status, created_at, updated_at)
                 VALUES (?1, 'b1', ?2, 99, ?3, 10, 'draft', ?4, ?4)",
                params![id, title, format!("{title}的内容"), now_iso()],
            )?;
            Ok(())
        })
        .expect("写新章");
}

fn edit_chapter(ctx: &AppContext, id: &str, content: &str) {
    ctx.store()
        .with_conn(|conn| {
            conn.execute(
                "UPDATE chapter SET content = ?2, word_count = ?3, updated_at = ?4 WHERE id = ?1",
                params![id, content, content.len() as i64, now_iso()],
            )?;
            Ok(())
        })
        .expect("改章");
}

fn chapter_title(conn: &Connection, id: &str) -> Option<String> {
    conn.query_row(
        "SELECT title FROM chapter WHERE id = ?1",
        params![id],
        |row| row.get(0),
    )
    .ok()
}

fn chapter_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM chapter", [], |row| row.get(0))
        .expect("数章")
}

fn tombstoned(ctx: &AppContext, table: &str, row_id: &str) -> bool {
    ctx.store()
        .with_conn(|conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM sync_tombstone WHERE table_name = ?1 AND row_id = ?2",
                params![table, row_id],
                |row| row.get(0),
            )?;
            Ok(count > 0)
        })
        .expect("查墓碑")
}

// ---------- 场景 1：A 写第 5 章、B 写第 6 章 → 双向齐全 + 幂等 ----------

#[test]
fn e2e1_divergent_chapters_both_sides() {
    let server = RealServer::start();
    let a = device("a");
    let b = device("b");
    seed_base(&a);
    seed_base(&b);
    a.set_setting("sync_remote_url", Some(&server.url))
        .expect("配 url");
    b.set_setting("sync_remote_url", Some(&server.url))
        .expect("配 url");

    insert_chapter(&a, "c5", "第五章");
    insert_chapter(&b, "c6", "第六章");

    // A 同步上传 c5 → B 同步拉齐并上传 c6 → A 再同步拿 c6。
    let status = a.sync_run().expect("A 第一次同步");
    assert_eq!(status.state, SyncState::Synced);
    let status = b.sync_run().expect("B 第一次同步");
    assert_eq!(status.state, SyncState::Synced);
    let status = a.sync_run().expect("A 第二次同步");
    assert_eq!(status.state, SyncState::Synced);

    // 两库均含两章内容。
    for (label, ctx) in [("A", &a), ("B", &b)] {
        ctx.store()
            .with_conn(|conn| {
                assert_eq!(chapter_title(conn, "c5").as_deref(), Some("第五章"), "{label} 缺第五章");
                assert_eq!(chapter_title(conn, "c6").as_deref(), Some("第六章"), "{label} 缺第六章");
                assert_eq!(chapter_count(conn), 6, "{label} 章数不对");
                Ok(())
            })
            .expect("{label} 查库");
    }

    // B 再同步幂等：状态 synced、章数与标题不变。
    let status = b.sync_run().expect("B 幂等同步");
    assert_eq!(status.state, SyncState::Synced);
    b.store()
        .with_conn(|conn| {
            assert_eq!(chapter_count(conn), 6);
            assert_eq!(chapter_title(conn, "c5").as_deref(), Some("第五章"));
            Ok(())
        })
        .expect("B 幂等后查库");
    let _ = server.dump(); // 服务器库可打开即一致
}

// ---------- 场景 2：同章双侧都改 → 冲突 → 三种裁决 ----------

#[test]
fn e2e2_resolve_use_remote() {
    let server = RealServer::start();
    let a = device("a");
    let b = device("b");
    seed_base(&a);
    seed_base(&b);
    a.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");
    b.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");

    // 建基线。
    a.sync_run().expect("A 建基线");
    b.sync_run().expect("B 建基线");

    // A 改 c1 并上传；B 改同一章后同步 → 冲突卡片。
    edit_chapter(&a, "c1", "A 改的第一章");
    a.sync_run().expect("A 上传改动");
    edit_chapter(&b, "c1", "B 改的第一章");
    let status = b.sync_run().expect("B 触发冲突");
    assert_eq!(status.state, SyncState::Conflict);
    assert_eq!(status.conflicts.len(), 1);
    assert_eq!(status.conflicts[0].table, "chapter");
    assert_eq!(status.conflicts[0].row_id, "c1");

    // 裁决「用服务上的」：本地行被远端覆盖，服务端仍是 A 的版本。
    let status = b
        .sync_resolve(vec![SyncDecisionInput {
            table: "chapter".into(),
            row_id: "c1".into(),
            action: SyncDecisionAction::UseRemote,
        }])
        .expect("用服务上的");
    assert_eq!(status.state, SyncState::Synced);
    let conn = server.dump();
    assert_eq!(
        chapter_title(&conn, "c1"),
        Some("第一章".into()),
        "服务端未被改动"
    );
    b.store()
        .with_conn(|conn2| {
            let content: String = conn2
                .query_row("SELECT content FROM chapter WHERE id = 'c1'", [], |row| row.get(0))
                .expect("查本地 c1");
            assert_eq!(content, "A 改的第一章", "本地被远端覆盖");
            Ok(())
        })
        .expect("B 查库");
}

#[test]
fn e2e2_resolve_use_local_overwrites_remote() {
    let server = RealServer::start();
    let a = device("a");
    let b = device("b");
    seed_base(&a);
    seed_base(&b);
    a.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");
    b.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");

    a.sync_run().expect("A 建基线");
    b.sync_run().expect("B 建基线");

    edit_chapter(&a, "c1", "A 改的第一章");
    a.sync_run().expect("A 上传改动");
    edit_chapter(&b, "c1", "B 改的第一章");
    let status = b.sync_run().expect("B 触发冲突");
    assert_eq!(status.state, SyncState::Conflict);

    // 裁决「用本地的」：上传后远端被本地覆盖。
    let status = b
        .sync_resolve(vec![SyncDecisionInput {
            table: "chapter".into(),
            row_id: "c1".into(),
            action: SyncDecisionAction::UseLocal,
        }])
        .expect("用本地的");
    assert_eq!(status.state, SyncState::Synced);
    let conn = server.dump();
    let content: String = conn
        .query_row("SELECT content FROM chapter WHERE id = 'c1'", [], |row| row.get(0))
        .expect("查服务端 c1");
    assert_eq!(content, "B 改的第一章", "远端被本地覆盖");
}

#[test]
fn e2e2_resolve_skip_keeps_pending_and_no_upload() {
    let server = RealServer::start();
    let a = device("a");
    let b = device("b");
    seed_base(&a);
    seed_base(&b);
    a.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");
    b.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");

    a.sync_run().expect("A 建基线");
    b.sync_run().expect("B 建基线");

    edit_chapter(&a, "c1", "A 改的第一章");
    a.sync_run().expect("A 上传改动");
    edit_chapter(&b, "c1", "B 改的第一章");
    let status = b.sync_run().expect("B 触发冲突");
    assert_eq!(status.state, SyncState::Conflict);

    // 裁决「跳过」：清单保留、不上传（服务端仍是 A 的版本）。
    let status = b
        .sync_resolve(vec![SyncDecisionInput {
            table: "chapter".into(),
            row_id: "c1".into(),
            action: SyncDecisionAction::Skip,
        }])
        .expect("跳过");
    assert_eq!(status.state, SyncState::Conflict);
    assert_eq!(status.conflicts.len(), 1, "跳过的冲突保留在待决清单");
    assert_eq!(b.sync_status().expect("查状态").pending_conflicts.len(), 1);
    let conn = server.dump();
    let content: String = conn
        .query_row("SELECT content FROM chapter WHERE id = 'c1'", [], |row| row.get(0))
        .expect("查服务端 c1");
    assert_eq!(content, "A 改的第一章", "跳过时不上传");
}

// ---------- 场景 3：删除 → 墓碑同步、对端行消失 ----------

#[test]
fn e2e3_delete_entity_with_tombstone() {
    let server = RealServer::start();
    let a = device("a");
    let b = device("b");
    seed_base(&a);
    seed_base(&b);
    a.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");
    b.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");

    // 双方各播一个实体并同步齐全。
    for (ctx, id, name) in [(&a, "e1", "林昭"), (&b, "e2", "沈观澜")] {
        ctx.store()
            .with_conn(|conn| {
                conn.execute(
                    "INSERT INTO codex_entity (id, book_id, category, name, aliases, summary, status, is_pinned, source, created_at, updated_at)
                     VALUES (?1, 'b1', 'character', ?2, '[]', '', 'active', 0, 'manual', ?3, ?3)",
                    params![id, name, T0],
                )?;
                Ok(())
            })
            .expect("播实体");
    }
    a.sync_run().expect("A 同步");
    b.sync_run().expect("B 同步");
    a.sync_run().expect("A 拉齐 B 的实体");

    // A 删除 e1 → 同步 → B 端消失、墓表有记录。
    a.store()
        .with_conn(|conn| {
            conn.execute("DELETE FROM codex_entity WHERE id = 'e1'", [])?;
            Ok(())
        })
        .expect("A 删实体");
    a.sync_run().expect("A 上传删除");
    b.sync_run().expect("B 应用删除");

    let conn = server.dump();
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM codex_entity WHERE id = 'e1'", [], |row| row.get(0))
        .expect("查服务端 e1");
    assert_eq!(count, 0, "服务端实体已删");
    b.store()
        .with_conn(|conn| {
            let count: i64 = conn
                .query_row("SELECT COUNT(*) FROM codex_entity WHERE id = 'e1'", [], |row| row.get(0))
                .expect("查 B 端 e1");
            assert_eq!(count, 0, "B 端实体已消失");
            Ok(())
        })
        .expect("B 查库");
    assert!(tombstoned(&b, "codex_entity", "e1"), "B 墓碑表有记录");
}

// ---------- 场景 4：快照回滚 → 同步恢复一致 ----------

#[test]
fn e2e4_snapshot_rollback_recovered() {
    let server = RealServer::start();
    let dir = server.db_path.parent().expect("服务器目录").join("writers.db.snapshots");
    let a = device("a");
    let b = device("b");
    seed_base(&a);
    seed_base(&b);
    a.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");
    b.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");

    // 建基线 → A 写 c5 并上传（此时服务器快照目录里已有不含 c5 的旧快照）。
    a.sync_run().expect("A 建基线");
    b.sync_run().expect("B 建基线");
    insert_chapter(&a, "c5", "第五章");
    a.sync_run().expect("A 上传 c5");
    b.sync_run().expect("B 拉齐 c5");

    // 手工把远端库换回旧快照。
    let mut snapshots: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("读快照目录")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    assert!(!snapshots.is_empty(), "服务器有历史快照");
    snapshots.sort();
    std::fs::copy(&snapshots[0], &server.db_path).expect("回滚远端库");
    let conn = server.dump();
    assert_eq!(chapter_count(&conn), 4, "回滚后远端回到不含 c5 的旧状态");

    // A 同步：本地仍保有 c5 → 上传覆盖，恢复一致。
    let status = a.sync_run().expect("A 回滚后同步");
    assert_eq!(status.state, SyncState::Synced);
    let conn = server.dump();
    assert_eq!(chapter_count(&conn), 5, "远端恢复到含 c5 的一致状态");

    // B 同步也能跟上。
    let status = b.sync_run().expect("B 回滚后同步");
    assert_eq!(status.state, SyncState::Synced);
    b.store()
        .with_conn(|conn| {
            assert_eq!(chapter_count(conn), 5);
            assert_eq!(chapter_title(conn, "c5").as_deref(), Some("第五章"));
            Ok(())
        })
        .expect("B 查库");
}

// ---------- 场景 5：错地址 / 断网 / 错 token → 报错清晰不崩溃 ----------

#[test]
fn e2e5_bad_address_and_bad_token() {
    let server = RealServer::start();
    let a = device("a");
    let b = device("b");
    seed_base(&a);
    seed_base(&b);

    // 错地址（端口不可达，等同断网）：报错且状态查询仍正常。
    a.set_setting("sync_remote_url", Some("http://127.0.0.1:1/writers.db"))
        .expect("配错地址");
    let error = a.sync_run().expect_err("错地址应报错");
    assert!(
        error.to_string().contains("拉取远端数据失败"),
        "错误信息可读：{error}"
    );
    let status = a.sync_status().expect("状态查询不受影响");
    assert!(status.pending_conflicts.is_empty(), "失败同步不产生待决冲突");

    // 错 token：HTTP 401，错误信息带状态码。
    b.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");
    b.set_setting("sync_token", Some("wrong-token")).expect("配错 token");
    let error = b.sync_run().expect_err("错 token 应报错");
    assert!(
        error.to_string().contains("401"),
        "错误信息含 HTTP 状态码：{error}"
    );
}
