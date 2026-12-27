# 02 · 运行记录、状态机与命令骨架

## 目标

实现流水线运行（run）的存储、状态枚举、决策日志、推进互斥，以及不依赖模型的命令和事件。调模型的步骤留给 03、04。

## 涉及文件

- 新增 `crates/writers-core/src/store/prose_run.rs`，在 `store/mod.rs` 里登记模块
- 新增 `crates/writers-core/src/commands/prose/mod.rs`，在 `commands/mod.rs` 里登记模块
- 修改 `crates/writers-core/src/shared/dto.rs`、`shared/events.rs`
- 修改 `crates/writers-core/src/commands/mod.rs`（`AppContext` 加一个字段）
- 修改 `src-tauri/src/lib.rs`（命令与事件转发）
- 修改 `src/api/types.ts`、`src/api/client.ts`，新增 `src/stores/proseRunStore.ts`
- 新增 `crates/writers-core/tests/prose_runs.rs`

## 任务

### 1. 存储层

`ProseRunRecord` 的字段与迁移里的列一一对应。提供：

```rust
pub fn insert_prose_run(conn: &Connection, record: &ProseRunRecord) -> AppResult<()>;
pub fn find_prose_run(conn: &Connection, id: &str) -> AppResult<Option<ProseRunRecord>>;
pub fn update_prose_run(conn: &Connection, record: &ProseRunRecord) -> AppResult<()>;
/// 本章所有未到终态的运行，按创建时间升序。
pub fn list_open_prose_runs(conn: &Connection, chapter_id: &str) -> AppResult<Vec<ProseRunRecord>>;
/// 本书最近一次带打样的日常档运行的打样原文。
pub fn latest_sample(conn: &Connection, book_id: &str) -> AppResult<Option<String>>;
```

`update_prose_run` 同时更新 `updated_at`。

### 2. 枚举与日志

在 `commands/prose/mod.rs` 里定义：

| 类型 | 取值 |
|---|---|
| `Tier` | `Daily`、`Lazy`、`Auto`，序列化为 `daily` / `lazy` / `auto` |
| `RunState` | `AwaitingCard`、`Choosing`、`Drafting`、`Reviewing`、`Revising`、`Capped`、`Landed`、`Finished`、`Blocked`，序列化为小写蛇形（`awaiting_card` 等） |

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub seq: u64,      // 从 1 起，每次加 1
    pub kind: String,  // outlines / choice / draft / review / revise / landed / blocked / rollback
    pub beat: u64,
    pub payload: serde_json::Value,
}
```

辅助函数：

```rust
pub const MAX_REVISION_ROUNDS: usize = 2;

/// 往日志末尾追加一条，seq 取现有最大值加 1，并刷新 updated_at。
pub fn append_log(record: &mut ProseRunRecord, kind: &str, beat: u64, payload: serde_json::Value);
/// 某一拍最近一条指定类型的日志。
pub fn last_entry<'a>(record: &'a ProseRunRecord, kind: &str, beat: u64) -> Option<&'a LogEntry>;
/// 当前拍自上一次「重新计数」以来修订了几轮（见 04）。
pub fn revise_count(record: &ProseRunRecord, beat: u64) -> usize;
pub fn is_terminal(state: RunState) -> bool; // Finished 或 Blocked
```

`revise_count` 的算法：找出该拍 `kind = "revise"` 且 `payload.reset = true` 的最后一条日志，数它及之后的 `revise` 条数（含它自己）；没有 `reset` 就数该拍全部 `revise` 条数。

### 3. DTO 与事件

`ProseRunDto`：`id`、`bookId`、`chapterId`、`tier`、`state`、`beatIndex`、`beatCount`（卡快照里的节拍数）、`sampleText`、`log`。提供 `to_dto(record)`。

在 `shared/events.rs` 里加：

```rust
pub const PROSE_UPDATE: &str = "prose://update";
pub const PROSE_CHUNK: &str = "prose://chunk";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProseUpdate {
    pub run: ProseRunDto,
    /// 仅在刚发生入稿时携带，值是入稿后的整章正文。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter_content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProseChunk {
    pub run_id: String,
    pub beat: u64,
    pub delta: String,
}
```

`ProseRunDto` 定义在 `shared/dto.rs`，`events.rs` 引用它。

### 4. 推进互斥

`AppContext` 加一个字段 `prose_active: Arc<Mutex<HashSet<String>>>`，记录正在后台推进的 run id。提供：

```rust
/// 占用成功返回 true；已被占用返回 false。
pub fn prose_try_acquire(&self, run_id: &str) -> bool;
pub fn prose_release(&self, run_id: &str);
```

所有会推进状态的命令（03 起接入）都遵守同一个规则：先 `prose_try_acquire`，失败就返回 `AppError::Validation("该运行正在推进中")`；推进结束或出错时必须 `prose_release`，用作用域守卫保证不遗漏。

### 5. 命令

本阶段实现四个命令，签名如下，参数与返回值都是 DTO：

| 命令 | 行为 |
|---|---|
| `get_prose_run(run_id)` | 返回运行，找不到报 `NotFound` |
| `list_prose_runs(chapter_id)` | 返回本章全部运行，按创建时间升序 |
| `cancel_prose_run(run_id)` | 终态的运行直接返回；否则把状态改为 `Blocked`，追加一条 `blocked` 日志（原因「用户取消」），再对已有的 `cancellations` 注册表按 run_id 置取消标记 |

其余七个命令（`start_prose_run`、`confirm_prose_card`、`choose_outline`、`resolve_capped`、`advance_prose_run`、`revise_last_beat`、`rollback_prose_run`）本阶段不实现，由 03 和 06 接入。

`cancel_prose_run` 在 `src-tauri/src/lib.rs` 里注册。前端的 `proseRunStore` 在本阶段提供 `loadRuns(chapterId)`、`upsert(run)`、`runsByChapter` 三个能力，并订阅 `prose://update`（收到后 `upsert`）与 `prose://chunk`（本阶段只存入 `chunksByRun`，03 的过程卡用）。

订阅的写法参照 `src/api/client.ts` 里对 `ai://chunk`、`ai://step` 的监听（约第 331 行起），在 `ChatPanel` 挂载时建立、卸载时取消。订阅放在 `proseRunStore` 的一个 `subscribe()` 方法里，由工作台页面调用一次。

### 6. 推进函数的签名（本阶段只定签名，03 填实现）

```rust
/// 推进一个运行，直到遇到暂停点或终态。每次状态变化调用 on_update，出文时调用 on_chunk。
/// 调用方必须已经通过 prose_try_acquire 拿到占用。
pub fn advance_prose_run(
    &self,
    run_id: &str,
    on_update: &mut dyn FnMut(ProseUpdate),
    on_chunk: &mut dyn FnMut(u64, &str),
) -> AppResult<ProseRunDto>;
```

本阶段实现为：读出运行后直接返回，不做任何事。

### 7. 后台推进的统一入口

所有会触发推进的命令都通过 `src-tauri/src/lib.rs` 里的一个辅助函数发起，不让命令本身阻塞到推进结束：

```rust
/// 起一个后台任务推进运行，命令立即返回。
fn spawn_prose_advance(app: tauri::AppHandle, ctx: Arc<AppContext>, run_id: String);
```

实现要点：用 `tauri::async_runtime::spawn` 包住一个 `spawn_blocking`，在阻塞任务里调用 `ctx.advance_prose_run`，回调里 `emit` 上面两个事件（`emit` 的写法照 `generate_stream` 命令，约第 801 行起）。阻塞任务开始时调用 `prose_try_acquire`，失败只记一条 warn 日志。

## 验收

`tests/prose_runs.rs`，写法参照 `tests/codex_api.rs`，至少覆盖：

- 插入一条运行后 `find_prose_run` 能读回全部字段；`list_open_prose_runs` 能查到它，状态改为 `finished` 后查不到。
- `append_log` 连续追加三条，`seq` 是 1、2、3。
- 同一个 run id 第二次 `prose_try_acquire` 返回 false，`prose_release` 之后返回 true。
- `cancel_prose_run` 对推进中的运行把状态改为 `Blocked`，日志末尾是一条 `blocked`；对已是 `Finished` 的运行不改动任何字段。
- 本书有一条带 `sample_text` 的日常档运行时 `latest_sample` 返回它；只有偷懒档运行时返回 `None`。
- `npm run build` 通过。

## 不做

- 不调模型，不写提示词。
- 不做过程卡的界面。
