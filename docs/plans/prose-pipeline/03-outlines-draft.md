# 03 · 梗概、出文、代码检查与入稿

## 目标

实现推进循环：生成梗概、按选择出文、做代码检查、通过后入稿、进入下一拍。接入 `start_prose_run`、`choose_outline`、`resolve_capped`、`advance_prose_run` 四个命令。本阶段结束后，三档都能在测试里用假网关跑通；审核只有代码检查这一道，模型审核在 04 加入。

## 涉及文件

- 新增 `crates/writers-core/src/commands/prose/prompts.rs`、`context.rs`、`outlines.rs`、`review.rs`
- 修改 `crates/writers-core/src/commands/prose/mod.rs`、`store/mod.rs`
- 修改 `src-tauri/src/lib.rs`
- 修改 `src/api/types.ts`、`src/api/client.ts`、`src/stores/proseRunStore.ts`
- 新增 `crates/writers-core/tests/prose_pipeline.rs`

## 任务

### 1. 卡快照

启动运行时把作战卡渲染成提示词直接可用的快照，存进 `card_snapshot`。定义在 `context.rs`：

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BeatView {
    pub cast: Vec<String>, // 实体名
    pub cast_ids: Vec<String>,
    pub goal: String,
    pub obstacle: String,
    pub entry_state: String,
    pub exit_state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardSnapshot {
    pub goal: String,
    pub ending_mood: String,
    pub constraints: Vec<String>,
    pub threads: Vec<String>, // 剧情线标题
    pub note: String,         // 作者补充：启动运行时输入框里的文字，可为空
    pub beats: Vec<BeatView>,
}

pub fn snapshot_card(conn: &Connection, chapter_id: &str, note: &str) -> AppResult<CardSnapshot>;
```

id 换名字：实体用 `codex::find_entity`，剧情线用剧情线表按 id 取标题的现有函数。查不到的 id 跳过。

### 2. 网关的取法

推进循环要能在测试里用假网关。把 02 留的签名拆成两层：

```rust
/// 两个槽位各取一个网关。
pub trait ProseGateways: Send + Sync {
    fn write(&self) -> &dyn ModelGateway;
    fn discuss(&self) -> &dyn ModelGateway;
}

/// 纯函数形态的推进循环，不依赖 AppContext。
pub fn advance_core(
    store: &Store,
    gateways: &dyn ProseGateways,
    run_id: &str,
    is_cancelled: &dyn Fn() -> bool,
    on_update: &mut dyn FnMut(ProseUpdate),
    on_chunk: &mut dyn FnMut(u64, &str),
) -> AppResult<ProseRunDto>;
```

`AppContext::advance_prose_run` 只做三件事：按 `ModelSlot::Write`、`ModelSlot::Discuss` 用 `resolve_model_for_slot` 与 `gateway_for` 取两个网关（写法参照 `commands/codex/plan.rs` 的 `generate_chapter_plan`），在 `cancellations` 注册表里登记一个取消令牌并让 `is_cancelled` 读它，然后调用 `advance_core`。

### 3. 推进循环

`advance_core` 读出运行后进入 `loop`，每一轮先做两件事：`is_cancelled()` 为真则把状态改为 `Blocked`、追加 `blocked` 日志（原因「用户取消」）并返回；然后按状态分派。每次状态变化都要先 `append_log`、再 `update_prose_run`、再调用 `on_update`。

| 当前状态 | 做什么 | 下一个状态 |
|---|---|---|
| `AwaitingCard`（刚进入 `advance_core` 时） | 日常、偷懒档在此返回（暂停，等作者在作战图面板确认）。全托档直接继续往下走 | `Choosing` |
| `Drafting`、`Reviewing`、`Revising`（刚进入 `advance_core` 时） | 一律视为从当前拍重新出文 | `Drafting` |
| `Choosing` | 该拍还没有 `outlines` 日志就生成梗概并记 `outlines`。偷懒、日常档在此返回（暂停）。全托档先过滤掉 `offPlan` 为 true 的选项，再让模型选一个（任务 5），记 `choice`（`by: "agent"`，带理由）；过滤后没有选项则状态改为 `Blocked`，记 `blocked`（原因「所有梗概都偏离计划」） | `Drafting` |
| `Drafting` | 按 `context.rs` 装配提示词并出文，记 `draft`（`{ text }`）。出文过程中通过 `on_chunk` 发送增量 | `Reviewing` |
| `Reviewing` | 运行 `review.rs` 的 `code_checks`。有问题时：修订次数达到 `MAX_REVISION_ROUNDS` 就进 `Capped`，否则进 `Revising`。没有问题就入稿（任务 7），记 `landed` | 通过：`Landed`；不通过：`Revising` 或 `Capped` |
| `Revising` | 带着审核问题重写，记 `revise`，再用新文本记一条 `draft` | `Reviewing` |
| `Capped` | 全托：照样入稿，`landed` 条目上加 `"passedReview": false` 和审核问题。日常、偷懒：在此返回（暂停） | `Landed` |
| `Landed` | 日常档一次运行只写一拍：直接改为 `Finished`。其他两档：已是最后一拍就改为 `Finished`，否则 `beat_index` 加 1 | `Choosing` 或 `Finished` |
| `Finished`、`Blocked` | 返回 | — |

### 4. 上下文装配

`context.rs` 提供：

```rust
pub fn assemble_beat_context(
    conn: &Connection,
    book_id: &str,
    chapter_id: &str,
    snapshot: &CardSnapshot,
    beat: usize,
    latest_sample: Option<&str>,
    choice: &serde_json::Value,
    feedback: Option<&str>,
) -> AppResult<String>;
```

返回一段带标签的文本，各块的顺序固定：

1. `【本章目标】`：`goal` 与 `endingMood`。
2. `【本章禁令】`：`constraints` 逐条列出；为空写「无」。
3. `【本章推进的剧情线】`：`threads` 逐条列出。
4. `【作者补充】`：`note`，为空则省略这一块。
5. `【本节拍】`：第几拍（共几拍）、目标、阻碍、入场状态、离场状态、出场人物。
6. `【本场人物卡】`：对 `beats[beat].cast_ids` 里的每个实体，列出名字、一句话简介、当前章有效的状态（`codex::list_states_valid_at`）、当前章有效的事实（`codex::list_facts_valid_at`，每个实体最多 6 条）。本书开启知情功能时（`codex_knowledge_enabled`），再列出该实体知道的记录（`codex::list_knowledge_by_knower`）里每条目标的描述。
7. `【正文尾部】`：`crate::agent::tail_slice(content, crate::agent::TAIL_CHARS)`。
8. `【文风参考】`：有打样时先写一句「以下是作者亲笔的打样，模仿它的用词、句长和语气」，再放打样；然后放现有的文风段。文风段的取法复用 `commands/mod.rs` 第 912 行附近装配文风段所用的函数。
9. `【禁用句式】`：文风档案 `banned_words` 逐条列出；为空则省略这一块。
10. `【所选梗概】`：梗概正文、补充说明（`choice.supplement`，可空）。
11. `【修改意见】`：`feedback` 有值时才出现。

本场人物卡整体不超过 3000 字，超出时按实体顺序截断并写一句「（人物卡已截断）」。

### 5. 梗概生成与全托自选

`outlines.rs` 提供：

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineOption {
    pub id: String,
    pub summary: String,
    pub off_plan: bool,
}

pub fn generate_outlines(gateway: &dyn ModelGateway, request: &ChatRequest) -> AppResult<Vec<OutlineOption>>;
pub fn choose_for_agent(gateway: &dyn ModelGateway, request: &ChatRequest) -> AppResult<(usize, String)>;
```

- 生成梗概的输入：卡快照、当前节拍、正文尾部。要求模型只输出 JSON：`{"options":[{"id":"o1","summary":"两三句话","offPlan":false}]}`。提示词里写明：选项必须围绕当前节拍的目标与阻碍展开；违反 `constraints` 或背离节拍目标的选项把 `offPlan` 设为 true。
- 校验：不足 3 个时报 `AppError::Internal("梗概数量不足")`，多于 5 个只取前 5 个；`id` 为空的补成 `o1`、`o2`。`offPlan` 缺省为 false。
- 全托自选的输入：过滤后的选项、本章禁令、当前节拍。要求只输出 `{"index":0,"reason":"一句话"}`。`index` 越界时报 `Internal`。

### 6. 出文与代码检查

`prompts.rs` 里定义 `DRAFT_SYSTEM`，内容如下（修订用的 `REVISE_USER_PREFIX` 见 04）：

> 你是中文小说的写作执行者。严格按给定的节拍、出场人物、梗概和禁令写正文，不自行增加人物、不开新剧情线、不替角色做计划外的重大决定。
> 只输出正文：不要标题，不要解释，不要复述梗概。
> 视角锁定在场人物当下能感知的范围，叙述者不跳出来总结或感慨。段尾不用比喻收束，不写「原来」「终究」「不过是」这类总结句。
> 一拍通常不超过 500 字，节拍写完就停，不要续写下一拍。
> 参照【文风参考】的用词、句长和语气；禁用句式一条都不要出现。
> 只能使用【本场人物卡】里的事实；角色不能说出或利用他不知道的事。

出文用 `gateway.chat_stream`，`temperature` 取模型记录里的值，`thinking_effort` 传 `None`。增量的节流照搬卡片流式现有的做法（累计 80 字或间隔 150ms 才发一次）；现有实现不能直接复用时，在 `commands/prose/mod.rs` 里按同样参数写一个小的节流函数。

`review.rs` 提供：

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewIssue {
    #[serde(rename = "type")]
    pub kind: String, // misattrib / logic / purple / drift
    pub quote: String,
    pub reason: String,
    pub suggestion: String,
}

pub fn code_checks(conn: &Connection, book_id: &str, beat: &BeatView, draft: &str) -> AppResult<Vec<ReviewIssue>>;
```

两条规则，都是「名字或别名整体出现」才算命中：

- 出场人：遍历本书 `status = "active"` 的实体及其别名（`codex::list_aliases`），草稿里出现了某个实体的名字或别名，而该实体 id 不在 `beat.cast_ids` 里，每有一个这样的实体记一条 `kind = "misattrib"`，`quote` 填命中的名字，`reason` 写「某某不在本拍出场人物里」。
- 禁用句式：文风档案（`codex::find_style_profile`）的 `banned_words` 里每一项，只要在草稿里出现，就记一条 `kind = "purple"`，`quote` 填该项。

重写（`Revising`）的提示词：原文、审核问题清单（逐条给出 `quote` 与 `suggestion`），要求只输出重写后的完整正文。重写不重新生成梗概，人物卡与文风参考不变。

### 7. 入稿

- 入稿文本是当前拍最近一条 `draft` 的 `text`，去掉首尾空白。
- 正文非空时，在入稿文本前补一个空行（两个换行）。入稿文本为空时不入稿，直接记 `blocked`（原因「出文为空」）。
- 写入用 `store/chapter.rs` 里只更新正文的方法；没有这样的函数就新增 `set_content(conn, chapter_id, content)`，不要走会改动其他章节字段的更新命令。
- 入稿后更新运行：`last_inserted_text` 设为入稿文本，记 `landed`（`{ text }`，未通过审核时再加 `passedReview: false` 与 `issues`），然后调用 `on_update`，`ProseUpdate.chapter_content` 填入稿后的整章正文。

### 8. 命令

| 命令 | 行为 |
|---|---|
| `start_prose_run(book_id, chapter_id, tier, sample?, intent?, chapter_content?)` | 见下方 |
| `confirm_prose_card(run_id)` | 状态必须是 `AwaitingCard`。按作战图面板上当前的卡重新取快照（带上原有的 `note`），写回 `card_snapshot`，记一条 `choice`（`{ confirmedCard: true }`，`beat` 为 0），状态改为 `Choosing`，保存后 `spawn_prose_advance` |
| `choose_outline(run_id, option_id, supplement?)` | 状态必须是 `Choosing`，全托档的运行拒绝。`option_id` 必须在该拍最近一条 `outlines` 里。记 `choice`（`optionId`、`summary`、`offPlan`、`by: "user"`、`supplement`），状态改为 `Drafting`，保存后 `spawn_prose_advance` |
| `resolve_capped(run_id, action, feedback?)` | 状态必须是 `Capped`。`action = "accept"`：按入稿流程处理。`action = "revise"`：记 `revise`（`reset: true`，带 `feedback`），状态改为 `Revising`，保存后 `spawn_prose_advance` |
| `advance_prose_run(run_id)` | 状态是 `Drafting`、`Reviewing`、`Revising` 之一时把状态改为 `Drafting` 并 `spawn_prose_advance`；其他状态返回 `Validation("该运行不在可恢复的状态")` |

`start_prose_run` 的步骤：

1. 章节必须属于这本书。
2. `chapter_content` 有值时先保存为该章正文（把前端未落库的草稿落库）。
3. 本章已有未到终态的运行时，返回 `Validation("本章已有进行中的写作")`。
4. 作战卡的 `beats` 为空时，先调用 `generate_chapter_plan(book_id, chapter_id, intent)` 补卡（`intent` 为空时传 `None`）。补卡后 `conflicts` 非空且档位不是全托时，这次运行要停在 `AwaitingCard`（见第 6 步）。作者自己生成或编辑过的卡不走这一步。
5. 日常档的 `sample` 去掉首尾空白后不能为空，否则返回 `Validation`。
6. 生成卡快照，插入运行记录：`log = []`，`sample_text` 只在日常档填写。第 4 步决定是否停下等待确认时状态写 `AwaitingCard`，否则写 `Choosing`；两种情况 `beat_index` 都是 0。
7. `spawn_prose_advance`，返回运行。

全托档在 `start_prose_run` 之后不会暂停，所以 `choose_outline` 对它的拒绝是必要的。

### 9. 前端

- `src/api/types.ts`、`src/api/client.ts` 加上四个命令的调用与类型。
- `proseRunStore` 加 `start`、`confirmCard`、`choose`、`resolveCapped`、`resume`、`cancel` 六个方法，内部调用 client 并 `upsert` 返回的运行。本阶段不做界面。

## 验收

`tests/prose_pipeline.rs` 里写一个假网关：

```rust
struct ScriptGateway {
    responses: Mutex<VecDeque<String>>, // 按调用顺序弹出
    requests: Mutex<Vec<ChatRequest>>,  // 记录每次请求
}
```

`chat` 弹出一条回复原样返回；`chat_stream` 弹出一条回复，按每段 40 个字符调用 `on_delta`，再把它作为 `content` 返回。`ProseGateways` 的测试实现让两个槽位共用同一个假网关。至少覆盖：

- 偷懒档：`start_prose_run` 后运行停在 `Choosing`，日志有一条 `outlines`；`choose_outline` 选一个没有问题的选项后，运行进入 `Choosing`，`beat_index` 是 1，章节正文末尾是新文本，`last_inserted_text` 与入稿文本一致。
- 日常档：选择梗概后入稿，状态是 `Finished`，`beat_index` 仍是 0。
- 日常档带打样启动时，运行的 `sample_text` 等于传入的打样；偷懒档启动时为空。
- 补卡后的卡有冲突时：偷懒档的运行停在 `AwaitingCard`，日志为空，正文没有变化；调用 `confirm_prose_card` 后状态是 `Choosing`，日志第一条是 `confirmedCard` 的 `choice`。全托档同样情况下不停，直接进入 `Choosing`。
- 补卡后的卡没有冲突时，运行直接进入 `Choosing`。
- 传入 `intent` 时，出文请求的消息里包含 `【作者补充】`。
- 全托档：三个节拍一气跑完，状态 `Finished`，日志里每一拍都有一条 `by = "agent"` 的 `choice`。
- 全托档的梗概全是 `offPlan: true` 时，状态是 `Blocked`。
- 草稿里出现不在本拍的实体名字时，`Reviewing` 后进入 `Revising`；重写两次仍命中的话日常档停在 `Capped`，全托档入稿且 `landed` 条目的 `passedReview` 是 false。
- 草稿里出现 `banned_words` 的一项时被代码检查拦下。
- `is_cancelled` 一开始就返回 true 时，状态是 `Blocked`，正文没有变化。
- 出文请求的消息里同时包含打样原文和禁用句式（从 `requests` 里断言）。
- 在仓库根目录运行 `cargo test`，全部通过；`npm run build` 通过。

## 不做

- 不做模型审核（04 做）。
- 不做过程卡界面（05 做）。
