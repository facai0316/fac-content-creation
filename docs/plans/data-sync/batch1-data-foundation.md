# 批次 1：数据底座 —— chat 入库 + 偏好迁移 + 同步基础设施表

前置：无。本批可独立发布：对话数据脱离 localStorage（5MB 限制 + 易丢），无同步功能。
全局设计与白名单见 [plan.md](plan.md)。

## 涉及文件

| 文件 | 现状 |
|---|---|
| `crates/writers-core/migrations/0016_sync_foundation.sql` | 新建 |
| `crates/writers-core/src/store/migrations.rs` | 0001~0015，追加 0016 注册 |
| `crates/writers-core/src/store/settings.rs` | 36 行，app_settings get/set，写入点无 updated_at |
| `crates/writers-core/src/commands/mod.rs` | 2803 行，命令实现在此；chat/settings 命令加在此处或新建子模块 |
| `src-tauri/src/lib.rs` | generate_handler 列表在 ~L973，追加注册 |
| `src/api/client.ts` | 前端 invoke 封装层（含浏览器 mock 分支），追加命令封装 |
| `src/hooks/useChat.ts` | 1109 行；localStorage 读写集中在 chatStorageKey(L117)、chatArchiveKey(L124)、archiveConversation(L132)、loadStoredMessages(L145)、persist(~L493) |
| `src/stores/workspaceStore.ts` | SELECTED_KEY / chapterKey(bookId) 偏好；deleteBook 里按 `chat:{id}:` 前缀清 localStorage(~L168) |
| `src/stores/draftStore.ts` | draftSelectKey(bookId) 偏好 |
| `src/stores/uiStore.ts` | THEME_MODE_KEY 偏好 |
| `src/components/ChatPanel.tsx` | COMPOSER_MODE_KEY / THINKING_EFFORT_KEY 偏好(~L470~534) |

## 任务

### T1 0016 迁移 SQL

1. `chat_session`(id TEXT PK, book_id, chapter_id, 外键级联删除到 book/chapter, archived_at NULL, created_at, updated_at)
2. `chat_message`(id TEXT PK, session_id 外键级联, role, content, payload TEXT 整体 JSON[cards/steps/draftQuotes 等], created_at, updated_at, 索引 session_id+created_at)
3. `sync_tombstone`(table_name, row_id, deleted_at, PK(table_name,row_id))
4. `ALTER TABLE app_settings ADD COLUMN updated_at TEXT`（存量行刷成空串即可）
5. `ALTER TABLE codex_alias ADD COLUMN updated_at TEXT NOT NULL DEFAULT ''`
6. 白名单全部表（见 plan.md，含 app_settings）建 `AFTER DELETE` 触发器写 sync_tombstone，deleted_at 用 `strftime('%Y-%m-%dT%H:%M:%fZ','now')`；触发器内先删同主键旧墓碑再插入（删行重生于其他路径时避免死墓碑堆积）
7. chat_session / chat_message 也加墓碑触发器（对话记录要同步）

### T2 settings 通用化

- settings.rs 的 set 写入点补 updated_at（`now_iso()`）
- 新命令 `get_setting(key) -> Option<String>` / `set_setting(key, value)`，注册进 lib.rs，client.ts 封装

### T3 chat 命令

- `list_chat_sessions(book_id, chapter_id) -> SessionDto[]`（含 archived）
- `list_chat_messages(session_id) -> MessageDto[]`
- `save_chat_messages(book_id, chapter_id, session_id, messages)`：现用会话 upsert + 删多余消息（对话结束整段落盘语义与现状一致，不逐条）
- `archive_chat_conversation(book_id, chapter_id, messages)`：新建 session 行（archived_at = now）+ 批量插消息，保留上限 20 条在查询侧裁剪
- DTO：message 的 cards/steps/draftQuotes 等整体进 payload JSON 列，不拆字段
- 注册 lib.rs + client.ts 封装（浏览器 mock 分支同 client.ts 现有 mock 模式补假实现）

### T4 useChat.ts 改造

- loadStoredMessages / persist / archiveConversation 三条路径改走 T3 命令；会话 id 用 chat_session 现用行（无则建）
- 保持外部行为与消息结构不变；流式结束落盘、刷新恢复语义不变
- 加载改为 async：hook 内已有加载时序的注意保持（具体以现读现改为准，不重构无关逻辑）

### T5 偏好迁移 app_settings

- uiStore / ChatPanel / workspaceStore / draftStore 的 localStorage 读写改 `get_setting` / `set_setting`（异步初始化，模式参照 uiStore 现有 saved 读取）
- key 沿用现名（SELECTED_KEY、chapterKey 前缀等），不再新增命名体系

### T6 启动一次性迁移

- 新增 bootstrap 模块（main.tsx 调用一次）：读 localStorage `chat:{book}:{chapter}`、`chat-archive:*` → 写 chat_session/chat_message（归档行 archived_at 取档案时间戳）；读偏好 keys → set_setting；全部成功后 removeItem 清除
- 幂等：key 不存在直接跳过；迁移失败不阻塞启动（下次启动重试）
- workspaceStore.deleteBook 里清 `chat:{id}:*` localStorage 的逻辑删除（chat_session 已外键级联），改为无操作

## 验收

- `cargo check` / `cargo test -p writers-core` 通过（新增 chat/settings 命令至少 1 条测试）
- `pnpm lint` + `tsc -b` 通过
- 手动：重启后对话记录/归档/composer 档位/主题/选中章节从 SQLite 恢复；localStorage 中不再有 chat:* 与偏好 key（mock 分支除外）
- 迁移跑第二次（幂等）不报错、不重复导入
