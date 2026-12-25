# 04 · 检索工具

## 目标

重做码字模式的只读检索工具：按当前章取值、返回完整内容、不截断；讨论模式的工具使用同一套实现。

## 前置

03 阶段完成并通过验收。

## 涉及文件

- `crates/writers-core/src/commands/codex/tools.rs`（从 `commands/codex.rs` 拆出工具实现）
- `crates/writers-core/src/commands/mod.rs`（工具装配）
- `crates/writers-core/src/agent/mod.rs`（工具结果回传）
- 新增 `crates/writers-core/tests/codex_tools.rs`

## 任务

### 1. 工具清单

| 工具 | 入参 | 返回 | 模式 |
|---|---|---|---|
| `search_facts` | `book_id`、`query` | 当前章有效的事实：实体名、事实、生效区间、`limits` | 码字、讨论 |
| `get_entity` | `book_id`、`name`（实体名或任一别名）、`chapter`（可空，默认当前章） | 该实体在该章有效的简介、别名、事实、状态、一跳关系、小传 | 码字、讨论 |
| `get_thread` | `book_id`、`thread_id` | 剧情线详情与全部推进记录 | 码字、讨论 |
| `list_threads` | `book_id`、`status`（可空） | 剧情线列表 | 码字、讨论 |
| `get_timeline` | `book_id`、`from_chapter`、`to_chapter` | 区间内每章的故事内时间、事件、结果 | 码字、讨论 |
| `who_knows` | `book_id`、`target_id` 或 `entity_id` | 知情记录；关闭时返回「知情功能未开启」 | 码字、讨论 |
| `grep_text`、`read_text` | 不变 | 不变 | 码字 |

- `search_codex` 和 `graph_snapshot` 删除，由上表取代。
- 当前章号由运行时注入，模型不需要也不能传入其他章；`get_entity` 的 `chapter` 参数只允许传入不大于当前章的值。

### 2. 匹配与返回

- `search_facts` 的匹配：先按实体名与 `codex_alias` 精确匹配定位实体，再在这些实体的事实里按关键词检索；关键词不足 2 字直接拒绝。不对事实正文做两字子串包含匹配——中文不分词，两字人名会命中大量噪音。单次最多 10 条，按实体分组。
- 返回的事实是完整文本，不做任何截断；单个工具返回不超过 1,000 token，超出时减少条数并附一句「还有更多结果，请缩小关键词」。
- 事实的生效区间以章号返回（由章节 id 换算），格式如「第 3 章起生效」「第 3–10 章生效」。

### 3. 讨论模式

讨论模式的工具清单在码字模式的基础上加上 `propose_codex`、`edit_codex`、`delete_codex`，它们的载荷改为 02 阶段的新变体，具体实现在 05 阶段完成。本阶段只保证讨论模式也能用上表里的只读工具。

## 验收

- 在第 5 章调用 `get_entity`，返回里没有第 8 章才生效的事实。
- `search_facts` 返回一条 79 字的事实时文本完整。
- 用两字人名查询时，不返回只在正文里含该字串、与本人无关的事实；用该人名的别名查询能命中本人。
- 传入大于当前章的 `chapter` 时返回校验错误。
- `knowledge_enabled` 关闭时 `who_knows` 返回「知情功能未开启」。
- 码字模式装配的工具里没有任何提案类工具（沿用现有的装配测试，断言更新为新清单）。

## 不做

- 不做提案类工具的载荷改造（05 阶段），不改界面。
