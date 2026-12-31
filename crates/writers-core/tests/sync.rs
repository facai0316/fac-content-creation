//! 数据同步集成测试：两台设备 + 假文件柜服务器，覆盖 T6 六场景。
//!
//! 假服务器用 std TcpListener 实现 sync_server.py 协议的最小子集
//! （GET+ETag / PUT+If-Match / token），可脚本化 PUT 行为（409）。
//!
//! 时间口径：播种数据用过去时刻 T0；编辑一律打真实 now（基线 = 上次同步的真实时刻，
//! 编辑必须晚于基线才能被判定为「基线后修改」）。

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};
use writers_core::commands::AppContext;
use writers_core::llm::secrets::{MemorySecretStore, SecretStore};
use writers_core::shared::dto::{SyncDecisionAction, SyncDecisionInput, SyncState};
use writers_core::shared::now_iso;
use writers_core::store::Store;

const TOKEN: &str = "test-token";
const T0: &str = "2026-01-01T00:00:00Z";

// ---------- 假文件柜服务器 ----------

/// PUT 行为脚本：Accept 正常收；Reject409 返回冲突（客户端应重走）。
enum PutScript {
    Accept,
    Reject409,
}

struct ServerState {
    /// 当前库文件内容；None = 服务器上还没有文件（GET 404）。
    db: Option<Vec<u8>>,
    puts: VecDeque<PutScript>,
}

struct FakeServer {
    url: String,
    state: Arc<Mutex<ServerState>>,
    /// 保活 listener；Drop 时关闭，worker 线程随之退出。
    _listener: TcpListener,
}

impl FakeServer {
    fn start() -> FakeServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("绑定端口");
        let port = listener.local_addr().expect("取端口").port();
        let worker_listener = listener.try_clone().expect("克隆 listener");
        let state = Arc::new(Mutex::new(ServerState {
            db: None,
            puts: VecDeque::new(),
        }));
        let worker_state = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in worker_listener.incoming() {
                let Ok(stream) = stream else { break };
                if let Err(error) = handle_connection(stream, &worker_state) {
                    eprintln!("假服务器连接处理失败：{error}");
                }
            }
        });
        FakeServer {
            url: format!("http://127.0.0.1:{port}/writers.db"),
            state,
            _listener: listener,
        }
    }

    fn etag() -> String {
        // 仅测试内部自洽，不需要真 sha256。
        "fake-etag".to_string()
    }

    /// 读取服务器当前库文件，落到临时文件后打开查询。
    fn dump(&self) -> Connection {
        let bytes = self.state.lock().expect("锁").db.clone().expect("服务器有库");
        let path = std::env::temp_dir().join(format!(
            "writers-sync-test-dump-{}.db",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&path, bytes).expect("写临时库");
        Connection::open(&path).expect("打开临时库")
    }
}

fn handle_connection(
    mut stream: TcpStream,
    state: &Arc<Mutex<ServerState>>,
) -> std::io::Result<()> {
    let (method, path, headers, body) = read_request(&mut stream)?;
    let authorized = headers.get("x-auth-token").map(String::as_str) == Some(TOKEN);
    if !authorized {
        return respond(&mut stream, 401, b"unauthorized");
    }
    match (method.as_str(), path.as_str()) {
        ("GET", "/writers.db") => {
            let guard = state.lock().expect("锁");
            match &guard.db {
                Some(bytes) => {
                    let etag = FakeServer::etag();
                    respond_with_header(
                        &mut stream,
                        200,
                        ("ETag", &etag),
                        bytes,
                    )
                }
                None => respond(&mut stream, 404, b"no file"),
            }
        }
        ("PUT", "/writers.db") => {
            let mut guard = state.lock().expect("锁");
            if let Some(script) = guard.puts.pop_front() {
                if matches!(script, PutScript::Reject409) {
                    drop(guard);
                    return respond(&mut stream, 409, b"stale");
                }
            }
            guard.db = Some(body);
            drop(guard);
            respond(&mut stream, 200, b"ok")
        }
        _ => respond(&mut stream, 404, b"not found"),
    }
}

fn read_request(
    stream: &mut TcpStream,
) -> std::io::Result<(
    String,
    String,
    std::collections::HashMap<String, String>,
    Vec<u8>,
)> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let mut headers = std::collections::HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let length: usize = headers
        .get("content-length")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    Ok((method, path, headers, body))
}

fn respond(stream: &mut TcpStream, status: u16, body: &[u8]) -> std::io::Result<()> {
    respond_with_header(stream, status, ("Connection", "close"), body)
}

fn respond_with_header(
    stream: &mut TcpStream,
    status: u16,
    header: (&str, &str),
    body: &[u8],
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        401 => "Unauthorized",
        404 => "Not Found",
        409 => "Conflict",
        _ => "Error",
    };
    let mut response = format!("HTTP/1.1 {status} {reason}\r\n");
    response.push_str(&format!("{}: {}\r\n", header.0, header.1));
    response.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    stream.write_all(response.as_bytes())?;
    stream.write_all(body)
}

// ---------- 设备构造 ----------

fn device(server: &FakeServer) -> AppContext {
    let store = Store::open_in_memory().expect("内存库");
    let ctx = AppContext::from_parts(
        store,
        Arc::new(MemorySecretStore::default()) as Arc<dyn SecretStore>,
        std::env::temp_dir(),
    );
    ctx.set_setting("sync_remote_url", Some(&server.url)).expect("配 url");
    ctx.set_setting("sync_token", Some(TOKEN)).expect("配 token");
    ctx
}

/// 两台设备共有的初始数据：一本书 + 两章（T0）。
fn seed_base(ctx: &AppContext) {
    ctx.store()
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO book (id, title, subtitle, synopsis, status, codex_options, created_at, updated_at)
                 VALUES ('b1', '测试书', NULL, NULL, 'draft', '{}', ?1, ?1)",
                params![T0],
            )?;
            for (index, (id, title, content)) in
                [("c1", "第一章", "旧内容一"), ("c2", "第二章", "旧内容二")]
                    .into_iter()
                    .enumerate()
            {
                conn.execute(
                    "INSERT INTO chapter (id, book_id, title, order_index, content, word_count, status, created_at, updated_at)
                     VALUES (?1, 'b1', ?2, ?3, ?4, ?5, 'draft', ?6, ?6)",
                    params![id, title, index as i64, content, content.len() as i64, T0],
                )?;
            }
            Ok(())
        })
        .expect("播种基础数据");
}

/// 编辑章节并打上当前真实时间戳（必须晚于上次同步的基线）。
fn edit_chapter(ctx: &AppContext, id: &str, content: &str) {
    let now = now_iso();
    ctx.store()
        .with_conn(|conn| {
            conn.execute(
                "UPDATE chapter SET content = ?2, word_count = ?3, updated_at = ?4 WHERE id = ?1",
                params![id, content, content.len() as i64, now],
            )?;
            Ok(())
        })
        .expect("改章");
}

fn chapter_content(conn: &Connection, id: &str) -> Option<String> {
    conn.query_row(
        "SELECT content FROM chapter WHERE id = ?1",
        params![id],
        |row| row.get(0),
    )
    .ok()
}

fn tombstoned(conn: &Connection, table: &str, row_id: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM sync_tombstone WHERE table_name = ?1 AND row_id = ?2",
        params![table, row_id],
        |row| row.get::<_, i64>(0),
    )
    .map(|count| count > 0)
    .unwrap_or(false)
}

// ---------- 场景 1：双端各改一章，合并双向齐全、无冲突 ----------

#[test]
fn scenario1_divergent_edits_merge_cleanly() {
    let server = FakeServer::start();
    let a = device(&server);
    let b = device(&server);
    seed_base(&a);
    seed_base(&b);

    // 各自先空同步一次建立基线（首端上传，次端拉平后再传）。
    let status = a.sync_run().expect("A 首次同步");
    assert_eq!(status.state, SyncState::Synced);
    let status = b.sync_run().expect("B 首次同步");
    assert_eq!(status.state, SyncState::Synced);

    // 分叉：A 改 c1，B 改 c2。
    edit_chapter(&a, "c1", "A 改的第一章");
    edit_chapter(&b, "c2", "B 改的第二章");

    let status = a.sync_run().expect("A 二次同步");
    assert_eq!(status.state, SyncState::Synced);
    let status = b.sync_run().expect("B 二次同步");
    assert_eq!(status.state, SyncState::Synced);
    // A 再同步一轮：拉取 B 在二次同步时才上传的 c2 改动。
    let status = a.sync_run().expect("A 三次同步");
    assert_eq!(status.state, SyncState::Synced);

    // 双向齐全：A 拿到 B 的 c2，B 拿到 A 的 c1。
    a.store()
        .with_conn(|conn| {
            assert_eq!(chapter_content(conn, "c2").as_deref(), Some("B 改的第二章"));
            assert_eq!(chapter_content(conn, "c1").as_deref(), Some("A 改的第一章"));
            Ok(())
        })
        .expect("A 查库");
    b.store()
        .with_conn(|conn| {
            assert_eq!(chapter_content(conn, "c1").as_deref(), Some("A 改的第一章"));
            assert_eq!(chapter_content(conn, "c2").as_deref(), Some("B 改的第二章"));
            Ok(())
        })
        .expect("B 查库");
}

// ---------- 场景 2：同章双侧都改 → 冲突 → 裁决 ----------

#[test]
fn scenario2_conflict_resolve_remote() {
    let server = FakeServer::start();
    let a = device(&server);
    let b = device(&server);
    seed_base(&a);
    seed_base(&b);
    a.sync_run().expect("A 首次同步");
    b.sync_run().expect("B 首次同步");

    edit_chapter(&a, "c1", "A 的版本");
    edit_chapter(&b, "c1", "B 的版本");
    b.sync_run().expect("B 先传自己的版本");

    // A 同步：检出冲突，状态 conflict，不上传。
    let status = a.sync_run().expect("A 检出冲突");
    assert_eq!(status.state, SyncState::Conflict);
    assert_eq!(status.conflicts.len(), 1);
    assert_eq!(status.conflicts[0].table, "chapter");
    assert_eq!(status.conflicts[0].row_id, "c1");
    assert_eq!(status.conflicts[0].label, "第一章");

    // 幂等：待决冲突存在时再跑直接返回清单，不上传（服务器上仍是 B 的版本）。
    let again = a.sync_run().expect("幂等重跑");
    assert_eq!(again.state, SyncState::Conflict);
    let dump = server.dump();
    assert_eq!(chapter_content(&dump, "c1").as_deref(), Some("B 的版本"));

    // sync_status 汇报待决清单。
    let info = a.sync_status().expect("状态查询");
    assert!(info.remote_url_configured);
    assert_eq!(info.pending_conflicts.len(), 1);

    // 裁决「用服务上的」：本地行就地覆盖为远端版本，随后上传成功。
    let status = a
        .sync_resolve(vec![SyncDecisionInput {
            table: "chapter".to_string(),
            row_id: "c1".to_string(),
            action: SyncDecisionAction::UseRemote,
        }])
        .expect("裁决用远端");
    assert_eq!(status.state, SyncState::Synced);
    a.store()
        .with_conn(|conn| {
            assert_eq!(chapter_content(conn, "c1").as_deref(), Some("B 的版本"));
            Ok(())
        })
        .expect("A 查库");
    let dump = server.dump();
    assert_eq!(chapter_content(&dump, "c1").as_deref(), Some("B 的版本"));
}

#[test]
fn scenario2_conflict_resolve_local() {
    let server = FakeServer::start();
    let a = device(&server);
    let b = device(&server);
    seed_base(&a);
    seed_base(&b);
    a.sync_run().expect("A 首次同步");
    b.sync_run().expect("B 首次同步");

    edit_chapter(&a, "c1", "A 的版本");
    edit_chapter(&b, "c1", "B 的版本");
    b.sync_run().expect("B 先传自己的版本");
    a.sync_run().expect("A 检出冲突");

    // 裁决「用本地的」：本地不动，上传后远端等于本地。
    let status = a
        .sync_resolve(vec![SyncDecisionInput {
            table: "chapter".to_string(),
            row_id: "c1".to_string(),
            action: SyncDecisionAction::UseLocal,
        }])
        .expect("裁决用本地");
    assert_eq!(status.state, SyncState::Synced);
    a.store()
        .with_conn(|conn| {
            assert_eq!(chapter_content(conn, "c1").as_deref(), Some("A 的版本"));
            Ok(())
        })
        .expect("A 查库");
    let dump = server.dump();
    assert_eq!(chapter_content(&dump, "c1").as_deref(), Some("A 的版本"));
}

// ---------- 场景 3：删除走墓碑 ----------

#[test]
fn scenario3_delete_propagates_via_tombstone() {
    let server = FakeServer::start();
    let a = device(&server);
    let b = device(&server);
    seed_base(&a);
    seed_base(&b);
    a.sync_run().expect("A 首次同步");
    b.sync_run().expect("B 首次同步");

    // A 删除 c2（触发器自动写墓碑），同步后 B 合并。
    a.store()
        .with_conn(|conn| {
            conn.execute("DELETE FROM chapter WHERE id = 'c2'", [])?;
            Ok(())
        })
        .expect("A 删章");
    a.sync_run().expect("A 上传删除");
    b.sync_run().expect("B 合并删除");

    a.store()
        .with_conn(|conn| {
            assert!(chapter_content(conn, "c2").is_none(), "A 无 c2");
            assert!(tombstoned(conn, "chapter", "c2"), "A 有墓碑");
            Ok(())
        })
        .expect("A 查库");
    b.store()
        .with_conn(|conn| {
            assert!(chapter_content(conn, "c2").is_none(), "B 的 c2 已删");
            assert!(tombstoned(conn, "chapter", "c2"), "B 有墓碑");
            Ok(())
        })
        .expect("B 查库");
}

// ---------- 场景 4：首次同步（无基线）同 id 内容不同 → 冲突 ----------

#[test]
fn scenario4_first_sync_conflict_without_baseline() {
    let server = FakeServer::start();
    let a = device(&server);
    let c = device(&server);
    seed_base(&a);
    a.sync_run().expect("A 上传初始库");

    // C 是新设备：本地 c1 与远端不同，从未同步过（无基线）→ 冲突。
    seed_base(&c);
    edit_chapter(&c, "c1", "C 的新版本");

    let status = c.sync_run().expect("C 首次同步");
    assert_eq!(status.state, SyncState::Conflict);
    assert_eq!(status.conflicts.len(), 1);
    assert_eq!(status.conflicts[0].row_id, "c1");

    // 未上传：服务器上仍是 A 的版本。
    let dump = server.dump();
    assert_eq!(chapter_content(&dump, "c1").as_deref(), Some("旧内容一"));
}

// ---------- 场景 5：PUT 409 → 重走后成功 ----------

#[test]
fn scenario5_put_409_retries_then_succeeds() {
    let server = FakeServer::start();
    let a = device(&server);
    let b = device(&server);
    seed_base(&a);
    seed_base(&b);
    a.sync_run().expect("A 首次同步");
    b.sync_run().expect("B 首次同步");

    // 两台设备各改不同章（无冲突），但 A 的 PUT 撞上 B 刚传过 → 409 → 重走。
    edit_chapter(&b, "c1", "B 改的第一章");
    b.sync_run().expect("B 上传");
    edit_chapter(&a, "c2", "A 改的第二章");
    server
        .state
        .lock()
        .expect("锁")
        .puts
        .push_back(PutScript::Reject409);

    let status = a.sync_run().expect("A 同步（经历 409 重走）");
    assert_eq!(status.state, SyncState::Synced);
    let dump = server.dump();
    assert_eq!(chapter_content(&dump, "c2").as_deref(), Some("A 改的第二章"));
    assert_eq!(chapter_content(&dump, "c1").as_deref(), Some("B 改的第一章"));
}

// ---------- 场景 6：远端库损坏 → 拒收报错 ----------

#[test]
fn scenario6_corrupt_remote_rejected() {
    let server = FakeServer::start();
    let a = device(&server);
    seed_base(&a);
    a.sync_run().expect("A 首次上传");

    // 服务器文件被写坏（垃圾字节）。
    server.state.lock().expect("锁").db = Some(vec![0xde, 0xad, 0xbe, 0xef]);

    let error = a.sync_run().expect_err("损坏远端必须报错");
    assert!(
        error.to_string().contains("完整性"),
        "错误应指向完整性校验：{error}"
    );
}

// ---------- 服务器脚本一键复制 ----------

#[test]
fn server_script_embedded() {
    let ctx = device(&FakeServer::start());
    let script = ctx.get_sync_server_script().expect("脚本");
    assert!(script.script.contains("If-Match"));
    assert!(script.command.contains("python3"));
}
