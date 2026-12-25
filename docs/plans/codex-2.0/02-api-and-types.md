# 02 · 接口、DTO 与前端类型

## 目标

把 01 阶段的每张表通过 tauri 命令暴露给前端，补齐前端类型、client 方法和 store，这一阶段不改界面。

## 前置

01 阶段完成并通过验收。

## 涉及文件

- `crates/writers-core/src/shared/dto.rs`：新增 DTO、输入类型、提案载荷变体
- `crates/writers-core/src/commands/codex/`：每类数据一个文件
- `src-tauri/src/lib.rs`：登记命令
- `src/api/types.ts`、`src/api/client.ts`
- `src/stores/codexStore.ts` 拆为 `codexStore`（事实与剧情账）、`chapterPlanStore`、`styleStore`、`proposalStore`

## 任务

### 1. DTO 与命令

每类数据三个命令：列表、保存、删除。列表命令以 `book_id` 为参数；作战图和章摘要以 `chapter_id` 为参数。

| 数据 | 命令 | 备注 |
|---|---|---|
| 实体 | 沿用现有 `list/save/delete_codex_entity` | 输入和返回补上新增字段 |
| 别名 | `codex_aliases`、`save_codex_alias`、`delete_codex_alias` | 按实体列出，保存时校验同书唯一 |
| 事实 | `codex_facts`、`save_codex_fact`、`delete_codex_fact` | |
| 状态 | `codex_states`、`save_codex_state`、`delete_codex_state` | |
| 关系 | 沿用现有命令 | 输入改用章节 id 区间，补 `is_secret`、`evidence` |
| 剧情线 | `codex_threads`、`save_codex_thread`、`delete_codex_thread` | |
| 时间线 | `codex_timeline`、`save_codex_timeline` | 删除随章节删除 |
| 知情 | `codex_knowledge`、`save_codex_knowledge`、`delete_codex_knowledge` | `knowledge_enabled` 关闭时返回空列表；仅供作者手动标记，不自动抽取 |
| 章摘要 | `codex_chapter_summary`、`save_codex_chapter_summary` | |
| 卷计划 | `codex_volume_plans`、`save_codex_volume_plan`、`delete_codex_volume_plan` | |
| 作战图 | `codex_chapter_plan`、`save_codex_chapter_plan` | |
| 文风档案 | `codex_style_profile`、`save_codex_style_profile` | 每书一份，没有时返回空值 |
| 样章 | `codex_style_samples`、`save_codex_style_sample`、`delete_codex_style_sample` | 每书最多 1 段启用 |
| 书级选项 | `save_codex_options` | 写入 `book.codex_options` |
| 未迁移的文风条目 | `codex_legacy_style_entries` | 只读，返回 01 阶段留在原表的文风类条目 |

所有命令都经过 01 阶段的写入端校验；校验失败返回 `AppError::Validation`。

### 2. 提案载荷

`CodexProposalPayload` 新增变体：`Fact`、`FactClose`、`State`、`Relation`（扩展现有变体）、`Thread`、`ThreadBeat`、`Summary`、`Entity`（扩展现有变体）。原有变体保留，用于读取迁移前留下的待确认提案，不再产生新的。每个新变体都带 `evidence` 字段。不新增 `Knowledge` 变体：知情只由作者手动保存，不进入抽取。

### 3. 前端

- `types.ts` 里每类数据一个接口，字段名与 DTO 一致。
- `client.ts` 补上表中的每个命令。
- 四个 store 各自只管自己的数据，提供 `loadBook` 和对应的保存、删除方法。

## 验收

- `cargo test` 通过；每类数据的保存、列表、删除各有一条测试。
- 前端 `tsc` 通过，四个 store 可以调用到全部新命令。
- `knowledge_enabled` 关闭时，知情列表为空。
- 保存超过 300 字的样章返回校验错误；启用第 2 段样章返回校验错误。
- 保存重复别名返回校验错误。
- 这一阶段界面没有变化。

## 不做

- 不改设定集页、右栏和任何提示装配。
