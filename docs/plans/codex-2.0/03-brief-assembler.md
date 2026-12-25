# 03 · 上下文装配器

## 目标

用新的装配器替换 `build_codex_block`：一次调用产出分层的结果，同时供续写使用和右栏预览。文风层在这一阶段只留出位置，内容由 06 阶段填充。

## 前置

01 阶段完成并通过验收。本阶段只需要 01 的 store 层，不依赖 02。

## 涉及文件

- 新增 `crates/writers-core/src/codex/mod.rs`、`brief.rs`（作战图与装配）、`layers.rs`（各层文本渲染）、`budget.rs`（预算与压缩）
- 修改 `crates/writers-core/src/agent/mod.rs`（`build_generation_messages`、`GENERATION_SYSTEM`、`ChapterContext`）
- 修改 `crates/writers-core/src/commands/mod.rs`（装配 `ChapterContext` 的地方）、`src-tauri/src/lib.rs`（`codex_preview` 命令）
- 新增 `crates/writers-core/tests/codex_brief.rs`

## 任务

### 1. 装配结果

```rust
pub struct Brief {
    pub cornerstone: Vec<FactDto>,     // 基石事实
    pub facts: Vec<EntityFacts>,        // 本章相关事实，按实体分组
    pub threads: Vec<ThreadDto>,        // 待处理剧情线
    pub knowledge: KnowledgeBoundary,   // 已知情 / 尚不知情
    pub recap: Recap,                   // 上一章摘要、卷目标与基调
    pub plan: ChapterPlanDto,           // 本章作战图
    pub fresh: Vec<String>,             // 本章新生效的事实与状态
}
```

同时提供 `render_system(style)` 与 `render_user(brief, context)` 两个渲染函数，以及 `estimate_tokens` 的分层数值。

### 2. 各层的选取规则

- **基石事实**：`codex_fact` 中 `is_pinned` 为 1 的条目，最多 6 条，由作者在设定页钉选。
- **本章相关事实**：出场实体 = 作战图 `cast` 与 `location_id` + 正文尾部 2,000 字中出现的实体名或别名（别名以 `codex_alias` 为准，整体出现才算命中）。对每个出场实体取当前章有效的：事实（全部，优先 habit、identity、daily）、状态（每个 `key` 取最新一条）、与它相连的关系（含秘密关系，秘密关系只有在该章作战图的 `threads` 里出现相关剧情线时才取）。
- **待处理剧情线**：状态为 open 或 advancing、且填了 `due_chapter_id` 且到期章不晚于当前章的伏笔；状态为 open 且最近推进距今超过 20 章的矛盾（没有 due 章的线只靠这条长期未推进提示，不排期）。最多 5 条。
- **知情边界**：仅当 `knowledge_enabled` 开启时装配，且只列作者手动标记过的记录。对出场实体，逐个列出它已知道的目标；对秘密关系和标了秘密的事实，列出「尚不知情」的相关出场人物。
- **前情**：上一章的章摘要与情绪落点；当前章所在的卷计划的 `goal` 与 `tone`。
- **本章新生效**：`from_chapter_id` 等于当前章的事实和状态，逐条列出，渲染时放在作战图之前并标注「本章刚发生变化」。

### 3. 预算与压缩

| 层 | 预算（token） |
|---|---|
| 角色与纪律 | 200 |
| 文风（06 阶段填充） | 1,000 |
| 基石事实 | 800 |
| 本章相关事实 | 1,600 |
| 待处理剧情线 | 300 |
| 前情与本章计划 | 1,200 |
| 正文尾部 | 3,000 |

预算常量写在 `budget.rs` 顶部。预算按「中文 1 字约 2 token」折算给足，正常情况不触发压缩——token 不是约束，注意力才是；要防的是全量注入稀释注意力和关键项被裁掉。压缩只是兜底，顺序：本章相关事实、样章、前情摘要。**本章相关事实设保底线**：每个作战图点名的出场实体至少保留 1 条身份事实与 1 条当前状态，只裁可选事实；不得裁到某个出场实体一条不剩。正文尾部、待处理剧情线不压缩。装配结果要带出「被裁掉了哪些条目」，供右栏显示。长书（100 章后）事实上千条时，1,600 token 装不下的部分走按需检索兜底。

### 4. 提示结构

system：

```text
[角色与纪律]
你是中文小说写作助手……不擅自引入新设定。
你知道全部设定。若下方给出知情边界，你写的人物只知道边界内的事。

[文风]            ← 06 阶段填充
```

user：

```text
【作品】书名与一句话简介
【基石设定】
【本章刚发生变化】     ← 有内容时才出现
【本章相关事实】按出场实体分组，每组：一句话简介、事实、状态、关系
【待处理剧情线】
【知情边界】           ← 开启时才出现
【前情】
【本章计划】
【正文最近内容】
【任务】
```

### 5. 替换旧逻辑

- `build_generation_messages` 改为调用 `render_system` 与 `render_user`；`ChapterContext.codex_block` 字段移除，换成 `Brief`。
- `codex_preview` 命令改为返回 `Brief` 的 DTO 和逐层的 token 估算、被裁掉的条目。
- 删除 `build_codex_block`、实体整包的注入渲染和对应的旧测试，新增测试覆盖下面的验收。

## 验收

- 给定第 5 章和作战图点名的一个实体，装配结果只包含该实体在第 5 章有效的事实与状态；第 8 章才生效的事实不出现。
- 正文尾部提到、但作战图没有点名的实体，其事实会进入「本章相关事实」。
- 第 5 章新生效的状态出现在「本章刚发生变化」里，同一 `key` 的旧状态不出现。
- 秘密关系在相关剧情线不在作战图时不进入结果。
- `knowledge_enabled` 关闭时没有「知情边界」段。
- 实体只以别名出现在正文尾部时，仍能被识别为出场实体。
- 把 60 条事实的实体放进装配，本章相关事实的 token 不超过 1,600，被裁掉的条目出现在返回结果里，且该实体的身份事实与当前状态仍在结果中。
- 续写生成的消息顺序与上面的提示结构一致。

## 不做

- 不改检索工具（04 阶段），不做作战图生成（05 阶段），不填文风内容（06 阶段）。
