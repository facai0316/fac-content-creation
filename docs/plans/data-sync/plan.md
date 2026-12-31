# 数据同步（两设备 · 腾讯云哑文件柜）· 总览

## 目标

公司/家里两台设备通过腾讯云服务器同步 writers.db。服务器仅一个 Python 标准库单文件脚本（GET/PUT），拉取、比对、合并、冲突解决全部在本端。同步仅手动触发：AppBar 新增「数据同步」页。

## 定稿决策

- 冲突策略：行级 LWW（`updated_at` 新者胜）+ 正文冲突弹给用户裁决
- secret / provider / model 不参与同步，每台设备各自配置
- 触发：仅手动（同步页按钮），无后台定时、无关窗兜底
- localStorage 尽可能迁入 SQLite（AI 对话记录是同步的前提）

## 同步白名单

| 分类 | 表 | 备注 |
|---|---|---|
| 正文 | book, chapter, draft | 行冲突需用户裁决 |
| 设定 | codex_entity, codex_entry, codex_relation, codex_event, codex_alias | codex_alias 需补 updated_at |
| 账本 | codex_ledger, codex_fact, codex_state, codex_thread, codex_timeline_v2, codex_knowledge, codex_chapter_summary, codex_volume_plan, codex_chapter_plan, codex_style_profile, codex_style_sample | |
| KV | app_settings | 加 updated_at；同步按 key 白名单过滤，UI 偏好（选中书/章节/草稿、主题）与 sync_* key 排除 |
| 对话 | chat_session, chat_message | 批次 1 新建 |

排除不同步：secret, provider, model（api_key_ref 依赖本地 secret）, usage_log, codex_maintenance_log, prose_runs, codex_proposal（临态工作流队列）。

## 关键设计

### LWW 与冲突判定

- 时间戳统一 RFC3339 UTC（现有 `now_iso()`），比较用 SQLite `julianday()`，避免字典序陷阱
- 基线：`app_settings` 存 `sync_last_synced_at`（上次成功同步时刻）
- 每行判定：本地与远端 `updated_at` 均 > 基线且内容不同 → 双方都改 → 正文表记冲突，其余表直接新者胜
- 无基线（首次同步）：同 id 行内容不同 → 正文表记冲突，其余表新者胜
- `chapter` / `draft` 任一字段差异即视为内容不同

### 墓碑（sync_tombstone）

- 表：`sync_tombstone(table_name, row_id, deleted_at)`
- 写入：每张白名单表建 `AFTER DELETE` 触发器自动写墓碑——删除入口分散在 commands/store 两层约 30 处，且级联删除（delete_book）与内部清理（extract 物化）无法逐一覆盖，触发器零 Rust 改动全覆盖
- 合并规则：墓碑 vs 行取新者胜（`deleted_at` vs `updated_at`）；墓碑赢则删行。远端墓碑合入本地墓碑表，随上传带走，幂等

### 合并流程（sync_run）

1. GET 下载远端库 → 临时文件，`integrity_check` + schema 版本校验（远端更新则报错提示升级 App）
2. `ATTACH` 远端库到本地连接，单事务内逐白名单表执行：LWW upsert + 远端墓碑应用 + 冲突收集
3. 有冲突 → 事务提交（LWW 部分已合并），状态置 `conflict`，**不上传**，返回冲突清单
4. 无冲突 → 更新 `sync_last_synced_at` → `VACUUM INTO` 导出干净快照（不含 WAL）→ `integrity_check` → PUT（`If-Match` 带下载时 ETag）
5. PUT 返回 409（另一台设备刚传过）→ 回到步骤 1 重走，上限 3 轮
6. 有待决冲突时用户在同步页逐条裁决（用服务上的 / 用本地的 / 跳过），全部裁决后（跳过视为待决保留）才进入步骤 4 上传

### 服务器脚本协议（sync_server.py，~40 行标准库）

- 启动：`python3 sync_server.py`（端口、数据目录、token 用顶部常量或环境变量）
- `GET /writers.db` → 文件 + `ETag`（内容 hash）；校验 `X-Auth-Token`
- `PUT /writers.db` → 校验 token + `If-Match`（不匹配返回 409）；写 tmp + rename 原子替换；被覆盖前保留最近 5 份快照；限制 50MB
- 其他路径一律 404

### 同步配置存放

`app_settings`：`sync_remote_url`、`sync_token`、`sync_last_synced_at`、`sync_pending_conflicts`（JSON）。这些 key 均不在同步白名单。

## 批次与会话承载

每个批次文件自包含（精确文件路径、现状、编号任务、验收命令），单会话直接跑一个文件，无需重新探索代码库。

| 批次 | 文件 | 状态 | 规模评估 |
|---|---|---|---|
| 1 数据底座 | [batch1-data-foundation.md](batch1-data-foundation.md) | 未开始 | 中偏满（chat 命令 + useChat 改造 + 偏好迁移） |
| 2 同步引擎 | [batch2-sync-engine.md](batch2-sync-engine.md) | 未开始 | 最重（通用合并 SQL + HTTP + 测试） |
| 3 同步页 UI | [batch3-sync-ui.md](batch3-sync-ui.md) | 未开始 | 中等（单页面 + store + 端到端验收） |

依赖：1 → 2 → 3 严格串行，每批结束是可发布点。

## 边界与不做的事

- 不做自动定时同步、无关窗兜底（定稿：仅手动）
- 不同步 provider/model/secret，新设备需重新配置模型（一次性成本）
- HTTP 明文传输，token 仅防裸奔不防中间人；介意时用腾讯云安全组限源 IP（文档提示，不做功能）
- 多书全量同步，不做选书同步
