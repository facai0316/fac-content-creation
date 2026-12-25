# 01 · 数据模型与存量迁移

## 目标

新增迁移 0007，建立 ADR 0005 定义的全部表，把现有数据迁移到新结构，并提供「按章节取有效值」的通用工具。

## 涉及文件

- 新增 `crates/writers-core/migrations/0007_codex_ledger.sql`
- 修改 `crates/writers-core/src/store/migrations.rs`（登记版本 7）
- `crates/writers-core/src/store/codex.rs` 拆为 `store/codex/` 目录：`mod.rs`、`entity.rs`、`alias.rs`、`fact.rs`、`state.rs`、`relation.rs`、`thread.rs`、`timeline.rs`、`knowledge.rs`、`summary.rs`、`style.rs`、`plan.rs`、`proposal.rs`、`range.rs`
- 新增 `crates/writers-core/tests/codex_ledger.rs`

## 任务

### 1. 迁移 0007 的建表部分

所有带 `chapter_id` 的列都引用 `chapter(id)`，`ON DELETE SET NULL`。

- **`codex_entity` 加列**：`bio TEXT NOT NULL DEFAULT ''`、`image_ref TEXT`、`prototype TEXT NOT NULL DEFAULT ''`、`faction_id TEXT REFERENCES codex_entity(id)`、`locked_fields TEXT NOT NULL DEFAULT '[]'`、`last_chapter INTEGER`。现有的 `summary` 作为一句话简介（不超过 30 字），`is_pinned` 作为「是否基石」。实体本身的名字记为一条别名，别名表与实体名共同用于检索。
- **`codex_alias`**：`id`、`book_id`、`entity_id`、`alias`、`created_at`。唯一约束：`(book_id, alias)`。索引：`(book_id, entity_id)`。检索与实体识别只认实体名或别名整体出现，不做两字子串包含匹配。
- **`codex_fact`**：`id`、`book_id`、`entity_id`（可空，空表示全书级）、`text`、`facet`、`slot`（可空）、`limits`（JSON，默认 `null`）、`from_chapter_id`、`to_chapter_id`、`source_chapter_id`、`evidence TEXT DEFAULT ''`、`origin TEXT DEFAULT 'manual'`、`locked INTEGER DEFAULT 0`、`is_pinned INTEGER NOT NULL DEFAULT 0`（基石，作者钉选）、`created_at`、`updated_at`。索引：`(book_id)`、`(entity_id)`、`(book_id, slot)`。
- **`codex_state`**：`id`、`book_id`、`entity_id`、`key`、`value`、`from_chapter_id`、`to_chapter_id`、`evidence`、`origin`、`locked`、时间戳。索引：`(book_id, entity_id, key)`。
- **`codex_relation` 加列**：`from_chapter_id`、`to_chapter_id`、`is_secret INTEGER NOT NULL DEFAULT 0`、`evidence TEXT DEFAULT ''`、`locked INTEGER DEFAULT 0`。
- **`codex_thread`**：`id`、`book_id`、`kind`、`title`、`summary`、`parties`（JSON 数组，实体 id）、`planted_chapter_id`、`due_chapter_id`（可空，唯一排期字段）、`status`、`last_beat_chapter_id`、`delivered_chapter_id`（可空）、`beats`（JSON 数组，每项含章 id 与一句话）、时间戳。索引：`(book_id, status)`。不设 `horizon` 与 `planned_span_chapters`；没有到期章的线只做「长期未推进」提示。
- **`codex_timeline`**：`chapter_id`（主键）、`book_id`、`story_time TEXT DEFAULT ''`、`events`（JSON 数组）、`outcome TEXT DEFAULT ''`、`updated_at`。
- **`codex_knowledge`**：`id`、`book_id`、`knower_id`、`target_type`（fact、relation、thread）、`target_id`、`learned_chapter_id`、`how`、时间戳。唯一约束：`(knower_id, target_type, target_id, learned_chapter_id)`。
- **`codex_chapter_summary`**：`chapter_id`（主键）、`book_id`、`summary`、`ending_mood TEXT DEFAULT ''`、`threads_touched`（JSON 数组）、`updated_at`。
- **`codex_volume_plan`**：`id`、`book_id`、`title`、`from_chapter_id`、`to_chapter_id`（可空）、`goal`、`planned_ending`、`tone`、时间戳。
- **`codex_chapter_plan`**：`chapter_id`（主键）、`book_id`、`intent TEXT DEFAULT ''`、`goal TEXT DEFAULT ''`、`cast`（JSON 数组，实体 id）、`location_id`（可空）、`threads`（JSON 数组，剧情线 id）、`ending_mood TEXT DEFAULT ''`、`conflicts`（JSON 数组）、`updated_at`。
- **`codex_style_profile`**：`book_id`（主键）、`banned_words`（JSON 数组）、`must_keep`（JSON 数组）、`character_voice`（JSON 数组，每项含 `entity_id`、`style`、`catchphrase`）、`updated_at`。不含 `voice_notes` 与语感蒸馏。
- **`codex_style_sample`**：`id`、`book_id`、`text`、`source_chapter_id`、`active INTEGER DEFAULT 0`、`created_at`。每本书最多 1 段启用；启用即注入，不作为候选池维护。
- **`book` 加列**：`codex_options TEXT NOT NULL DEFAULT '{}'`，其中 `knowledge_enabled` 控制知情查询与注入开关，默认关闭。
- **`codex_proposal` 加列**：`dedup_key TEXT`。索引：`(book_id, dedup_key, status)`。

枚举值：

| 字段 | 可选值 |
|---|---|
| `codex_fact.facet` | identity、appearance、habit、ability、travel、daily、detail、rule |
| `codex_state.key` | location、possession、role、goal、mood、health |
| `codex_thread.kind` | conflict、foreshadow、hook |
| `codex_thread.status` | open、advancing、paid_off、abandoned、delivered |
| `codex_knowledge.how` | seen、told、inferred |
| `origin` | manual、ai |

### 2. 迁移 0007 的数据搬迁部分（同一条迁移里的 SQL）

- **条目到事实**：`codex_entry` 中 `entity_id` 不为空、`kind` 为 profile、rule、note 的行，写入 `codex_fact`。`text` 取 `content`，`facet` 按 `kind` 映射（rule 对应 rule，其余对应 detail），`source_chapter_id` 为空。
- **全书级条目**：`entity_id` 为空且 `is_pinned` 为 1 的条目，写成 `entity_id` 为空的事实。
- **实体名进别名表**：现有每个实体的 `name` 写一条 `codex_alias`，供检索与正文实体识别使用。
- **文风类条目**：`kind` 为 style 的条目不搬迁，保留在原表里，由 02 阶段的接口列出交给作者处理。
- **章号换成章节 id**：条目和关系上原有的 `from_chapter`、`to_chapter` 是章号，按「该书 `order_index + 1` 等于章号」找到章节 id 写入新列；找不到对应章节时，起点记为空（从头生效），终点记为该书最后一章。
- **事件到时间线**：`codex_event` 中有 `chapter_index` 的行，按所属章聚合写进 `codex_timeline.events`，`story_time` 取事件的 `story_time`；`chapter_index` 为空的事件不搬迁。

### 3. store 层

- 每张表一个文件，提供 `list`、`find`、`insert`、`update`、`delete`；带区间的表再提供 `list_valid(conn, book_id, chapter_id)`。
- `range.rs` 提供两个函数，所有区间查询都通过它们：
  - `chapter_order(conn, chapter_id) -> i64`：取章节顺序号。
  - `is_valid_at(from_chapter_id, to_chapter_id, order) -> bool`：起点为空或顺序号不超过当前，且终点为空或顺序号不小于当前。
- 同类替换：`insert` 状态时，若同一实体、同一 `key` 有仍有效的旧记录，把旧记录的 `to_chapter_id` 设为当前章的前一章（当前章是第一章时不关闭旧记录，改为把旧记录的 `to_chapter_id` 设为当前章，新记录同样从当前章生效，读取时取 `from` 顺序号最大的那条）。事实按 `slot` 做同样的处理，`slot` 为空时不替换。
- 删除实体时级联删除该实体的事实、状态、别名和作战图里的引用。

### 4. 写入端校验

放在 store 层之上的校验函数，所有写入口（手工保存和提案确认）共用：

| 内容 | 规则 |
|---|---|
| 实体 `summary` | 不超过 30 字 |
| 事实 `text` | 普通事实不超过 80 字；`facet=rule` 的规则类不超过 150 字 |
| 章摘要 `summary` | 不超过 300 字 |
| 样章 `text` | 不超过 300 字 |
| 样章启用数 | 每本书最多 1 段 |
| 别名 `alias` | 非空，同一本书内唯一 |
| 钉住的事实 | 每本书最多 6 条，超出时拒绝并提示 |

## 验收

- 新库从零迁移到版本 7 不报错；带版本 6 数据的库迁移后数据如下：实体条目成为事实、章号区间成为章节 id 区间、事件进入时间线、文风类条目留在原表。
- 在书的中间插入一章后，原先「第 3 章到第 10 章生效」的事实仍在同样的两章之间生效。
- 新增一条同 `key` 的状态后，旧的记录在当前章之前生效、当前章起不再生效。
- 写入 81 字的普通事实返回校验错误；写入 120 字的规则类事实成功；写入 151 字的规则类事实返回校验错误。
- 同一本书登记重复别名返回唯一约束错误。

## 不做

- 不改前端，不改 tauri 命令，不改提示装配。
