# 批次 2：同步引擎（Rust）+ 命令层 + 服务器脚本

前置：批次 1 已完成（sync_tombstone + 触发器 + chat 表 + updated_at 补列已就位）。
本批可独立发布：纯增量命令，无 UI，不破坏现有功能。
全局设计与白名单见 [plan.md](plan.md)（LWW 规则、墓碑规则、合并流程、脚本协议四节是本批的实现契约）。

## 涉及文件

| 文件 | 现状 |
|---|---|
| `crates/writers-core/src/sync/` | 新模块：mod.rs 编排、tables.rs 白名单、merge.rs 合并、remote.rs HTTP、export.rs 导出 |
| `crates/writers-core/assets/sync_server.py` | 新建 |
| `crates/writers-core/src/commands/mod.rs` | 追加 sync_* 命令实现 |
| `src-tauri/src/lib.rs` | generate_handler 追加注册 |
| `crates/writers-core/tests/sync.rs` | 新建集成测试 |
| 依赖 | `ureq` 已在 writers-core Cargo.toml，无需新增 |

## 任务

### T1 白名单注册（tables.rs）

- 每张白名单表一条注册：表名、主键列、列清单（列驱动通用 SQL 生成，不逐表手写 merge）、`conflict_to_user: bool`（仅 book 之外……准确说仅 chapter / draft 为 true；book 行冲突直接 LWW——书行改动只有标题/简介，弹框价值低）
  （实现时以「chapter、draft 弹框，其余静默」为准）
- app_settings 特殊：主键 key，白名单 key 列表过滤（composer/thinking 档位类，实施时从 ChatPanel 常量取现名）
- excluded：secret/provider/model/usage_log/codex_maintenance_log/prose_runs/codex_proposal

### T2 合并（merge.rs）

- `ATTACH` 远端临时库，单事务内按表执行：
  - LWW upsert：远端行 updated_at 新 → `INSERT OR REPLACE`；本地新 → 不动
  - 冲突收集：基线（`sync_last_synced_at`）双侧皆改且内容不同（或无基线同 id 内容不同）且 `conflict_to_user` → 记入冲突清单（表、id、人类可读名：chapter/draft 取 title，其他表不需要）
  - 非弹框表直接 LWW 静默
- 远端墓碑应用：`julianday(deleted_at)` vs `julianday(updated_at)`，墓碑赢 → DELETE 本地行（触发器自动补本地墓碑）；同时把远端墓碑行 `INSERT OR IGNORE` 进本地 sync_tombstone
- 本地墓碑对远端行的处理在同一次合并中对称完成（远端行 older 于本地墓碑 → 远端拉下来也会被删；上传整库自然带走）
- 时间比较一律 `julianday()`，禁用字典序
- 事务提交后返回 SyncReport{ merged_tables, conflicts, tombstones_applied }

### T3 导出与上传（export.rs / remote.rs）

- export：`VACUUM INTO` 临时文件 → `PRAGMA integrity_check` → 计算 SHA-256
- remote.rs（ureq）：`GET` 读 ETag 存下；`PUT` 带 `If-Match` + `X-Auth-Token`；409 → 返回重试信号；超时 30s；错误信息带响应体
- mod.rs 编排 plan.md 合并流程 1~5，409 重走上限 3 轮；成功后 set `sync_last_synced_at`
- 冲突待决清单持久化：`set_setting('sync_pending_conflicts', JSON)`；`sync_resolve(decisions)` 应用裁决（用服务上的 = 就地覆盖本地行；用本地的 = 不动，上传时自然覆盖远端；跳过 = 保留在待决清单）；清单清空后走 export + PUT

### T4 服务器脚本 assets/sync_server.py

按 plan.md 脚本协议实现（~40 行标准库）：token、GET+ETag、PUT tmp+rename、If-Match 409、5 份快照轮转、50MB 限制。
命令 `get_sync_server_script() -> { script, command }` 返回脚本内容与启动命令文本。

### T5 命令层与注册

- `sync_run() -> SyncStatus`（idempotent：待决冲突存在时直接返回清单不上传）
- `sync_resolve(decisions) -> SyncStatus`
- `sync_status() -> { remote_url_configured, last_synced_at, pending_conflicts }`
- 注册进 lib.rs

### T6 集成测试 tests/sync.rs

1. 双端各建内存/临时库：A 改 chapter X，B 改 chapter Y → 合并双向齐全、无冲突
2. A、B 都改同一章 → 冲突清单含该章；resolve 用远端 → 本地行等于远端；resolve 用本地 → 上传后远端等于本地
3. A 删实体（触发器出墓碑）→ B 合并后行消失、墓碑同步
4. 首次同步（无基线）同 id 内容不同 → 冲突
5. PUT 409 → 重走后成功（ureq 测试用本地 std TcpListener 假服务或拆纯函数测）
6. 远端库损坏（写入垃圾字节）→ 拒收报错

## 验收

- `cargo test -p writers-core` 全绿（含 T6 六场景）
- `cargo check` / `cargo clippy` 无新告警
- 手动 curl 验证脚本：GET 带 ETag；PUT 错 If-Match → 409；PUT 6 次快照轮转保留 5 份；错 token → 401
