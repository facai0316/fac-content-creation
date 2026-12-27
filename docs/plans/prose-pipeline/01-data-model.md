# 01 · 数据模型与作战卡节拍

## 目标

新增迁移 0012：给作战卡加节拍与禁令两列，建立流水线运行表。生成作战卡时产出节拍，并提供节拍的校验。

## 涉及文件

- 新增 `crates/writers-core/migrations/0012_prose_pipeline.sql`
- 修改 `crates/writers-core/src/store/migrations.rs`（登记版本 12）
- 修改 `crates/writers-core/src/store/codex/plan.rs`
- 修改 `crates/writers-core/src/shared/dto.rs`
- 修改 `crates/writers-core/src/commands/codex/plan.rs`、`writeback.rs`
- 新增 `crates/writers-core/tests/prose_plan.rs`

## 任务

### 1. 迁移 0012

```sql
ALTER TABLE codex_chapter_plan ADD COLUMN beats TEXT NOT NULL DEFAULT '[]';
ALTER TABLE codex_chapter_plan ADD COLUMN "constraints" TEXT NOT NULL DEFAULT '[]';

CREATE TABLE prose_runs (
    id TEXT PRIMARY KEY,
    book_id TEXT NOT NULL REFERENCES book(id) ON DELETE CASCADE,
    chapter_id TEXT NOT NULL REFERENCES chapter(id) ON DELETE CASCADE,
    tier TEXT NOT NULL,
    state TEXT NOT NULL,
    beat_index INTEGER NOT NULL DEFAULT 0,
    card_snapshot TEXT NOT NULL DEFAULT '{}',
    sample_text TEXT,
    last_inserted_text TEXT,
    log TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX idx_prose_runs_chapter ON prose_runs(chapter_id);
```

`constraints` 是 SQLite 关键字，SQL 里一律写成带双引号的 `"constraints"`，现有代码处理 `"cast"` 列也是这样做的。

先看 `migrations/0010_draft.sql` 里外键和级联删除的写法，`prose_runs` 保持一致。

### 2. 作战卡存储层

在 `store/codex/plan.rs` 的 `ChapterPlanRecord` 里加两个字段：`beats: String`、`constraints: String`，都是 JSON 文本。同步修改 `CHAPTER_PLAN_COLS`、`map_chapter_plan`、`insert_chapter_plan`、`update_chapter_plan`、`upsert_chapter_plan`。

新增类型与函数：

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Beat {
    pub cast: Vec<String>,        // 实体 id
    pub goal: String,
    pub obstacle: String,
    pub entry_state: String,
    pub exit_state: String,
}

pub fn parse_beats(raw: &str) -> Vec<Beat>;
pub fn parse_constraints(raw: &str) -> Vec<String>;
```

### 3. DTO

`CodexChapterPlanDto` 与 `CodexChapterPlanInput` 各加两个字段：`beats: Vec<Beat>`、`constraints: Vec<String>`。输入里的两个字段都是 `Option`，缺省时沿用现值，与现有其他字段的处理方式一致。

### 4. 节拍校验

新增函数，放在 `store/codex/plan.rs`：

```rust
/// 返回（合法的节拍，冲突说明）。对不上的实体 id 从该拍的 cast 里剔除。
pub fn validate_beats(conn: &Connection, book_id: &str, beats: &[Beat]) -> AppResult<(Vec<Beat>, Vec<String>)>;
```

规则：

- 每拍的 `cast` 里的 id 必须是本书 `status = "active"` 的实体，对不上的剔除，并生成一条冲突说明：「第 N 拍的出场人物「某某」不是本书的有效实体，已剔除」。N 从 1 起。名字查不到时用 id 代替。
- 剔除后 `cast` 为空的拍保留，不报错。
- `constraints` 每条去掉首尾空白后必须非空且不超过 50 字，不满足的在校验时报 `AppError::Validation`。

### 5. 生成作战卡时产出节拍

- `commands/codex/plan.rs` 的 `PLAN_SYSTEM` 末尾追加下面这段要求：

  > 另外输出 beats（节拍数组，3 到 6 个，按发生顺序）与 constraints（本章禁令，字符串数组，可以为空）。每个节拍包含：cast（出场实体名数组，只能从【候选实体】里选）、goal（本拍要达成什么，一句话）、obstacle（阻碍是什么，一句话）、entryState（入场时的局面，一句话）、exitState（离场时应变成的状态，一句话）。禁令写具体的事，例如「不开新剧情线」「不引入新角色」。

- `writeback.rs` 的 `build_chapter_plan_from_output`（约第 1000 行）解析新增的两个字段：
  - 节拍里的 `cast` 是实体名，按章级 `cast` 现有的「名字换 id」逻辑换成 id，复用同一个匹配函数。
  - 解析后调用 `validate_beats`，把返回的冲突说明并入 `conflicts`。
  - 模型没输出 `beats` 或输出不是数组时，存空数组，不报错。
- `save_codex_chapter_plan`（作者手工保存）同样调用 `validate_beats`；手工保存时 `constraints` 不合格直接返回校验错误，不静默修正。

### 6. 前端类型

`src/api/types.ts` 的 `CodexChapterPlan`、`CodexChapterPlanInput` 加上 `beats`、`constraints`。本阶段不改编战图面板的界面。

## 验收

测试写在 `tests/prose_plan.rs`，写法参照 `tests/codex_writeback.rs`。至少覆盖：

- 版本 11 的库能迁移到版本 12，旧作战卡的 `beats` 与 `constraints` 读出来都是空数组。
- 给 `build_chapter_plan_from_output` 一段含 3 个节拍的模型输出，其中一拍的 `cast` 有一个名字不在候选实体里：结果是有 3 拍，那一拍的名字被剔除，`conflicts` 里有一条对应说明。
- 手工保存含 51 字禁令的作战卡，返回 `Validation` 错误。
- 在仓库根目录运行 `cargo test`，全部通过。

## 不做

- 不建运行记录的存取函数（02 做）。
- 不改生成作战卡的界面。
