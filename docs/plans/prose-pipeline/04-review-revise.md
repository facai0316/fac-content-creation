# 04 · 模型审核与修订

## 目标

在代码检查之后加一道模型审核，以四个质量问题为标准。审核不通过时带意见重写，重写满 2 轮仍不通过进入 `Capped`。

## 涉及文件

- 修改 `crates/writers-core/src/commands/prose/review.rs`、`prompts.rs`、`mod.rs`
- 新增 `crates/writers-core/tests/prose_review.rs`

## 任务

### 1. 审核提示词

`prompts.rs` 里定义 `REVIEW_SYSTEM`，内容如下：

> 你是小说正文的审核员，只按下面四条标准找问题，不做文采点评：
> 一、张冠李戴：有人说了或利用了他不知道的事；把一个角色的特征、台词、经历安到了另一个角色身上；出现了本拍之外的出场人物。
> 二、逻辑混乱：因果接不上；人物的行为与当前状态、动机矛盾；与给定事实冲突。
> 三、不合时宜的金句：段尾的总结式或感慨式句子、与场景情绪无关的比喻、禁用句式。
> 四、剧情发散：写进了节拍目标之外的事件、开了新剧情线、引入了新人物、做了计划外的重大决定。
> 只输出一个 JSON 对象：{"verdict":"pass"} 或 {"verdict":"fail","issues":[{"type":"misattrib|logic|purple|drift","quote":"草稿里逐字出现的一段，不少于 8 个字","reason":"为什么是问题","suggestion":"怎么改"}]}。没有问题时不要硬找。

### 2. 模型审核

`review.rs` 提供：

```rust
/// 返回（是否通过，有效的问题）。只调用 discuss 槽位。
pub fn model_review(gateway: &dyn ModelGateway, request: &ChatRequest) -> AppResult<(bool, Vec<ReviewIssue>)>;
```

- 审核的用户消息里放：`assemble_beat_context` 的产物（与出文用的是同一份装配结果，保证审核看到出文者看到的人物卡、知情边界与禁用句式）、`【待审核的正文】` 和草稿。不放出文过程的对话，也不放出文时的流式增量。
- 解析 JSON 的方式沿用 `build_chapter_plan_from_output` 现有的做法。解析失败时报 `Internal("审核结果不是合法的 JSON")`。
- `issues` 里每条的 `type` 不是四个值之一的，改成 `logic`。
- `quote` 必须在草稿里逐字出现且不少于 8 个字，不满足的条目丢弃。判断方式与 `verify_evidence`（`commands/codex/writeback.rs:34`）一致。
- `verdict` 是 `fail` 但丢弃后没有剩余条目时，按通过处理，并在日志的 `review` 条目里记 `"dropped": 丢弃的条数`。

### 3. 接入推进循环

`Reviewing` 状态的流程改为：

1. `code_checks` 得到代码检查的问题。
2. 不论代码检查有没有问题，都跑一次 `model_review`，方便日志完整。
3. 两份问题合并，记一条 `review`（`{ verdict, issues, codeIssues, dropped }`）。
4. 没有问题：入稿。
5. 有问题：`revise_count` 已达到 `MAX_REVISION_ROUNDS` 时进入 `Capped`，否则进入 `Revising`。

`Revising` 的出文请求用 `write` 槽位：系统消息仍是 `DRAFT_SYSTEM`，用户消息在原装配内容之后追加 `【上一稿】` 和 `【审核意见】`（每条写 `quote` 与 `suggestion`）。

`advance_prose_run` 的恢复路径不变：恢复时从当前拍重新出文，不依赖上一轮的审核结果。

## 验收

`tests/prose_review.rs` 复用 03 的假网关写法。至少覆盖：

- 模型审核返回 `pass` 时入稿，日志的 `review` 条目 `verdict` 是 `pass`。
- 模型审核返回一条 `quote` 在草稿里找不到的问题：该条被丢弃，`dropped` 是 1，运行按通过处理并入稿。
- 代码检查没有问题、模型审核返回两条有效问题：进入 `Revising`；重写后模型审核返回 `pass`，入稿。`requests` 里重写那一轮的消息包含两条 `suggestion`。
- 模型审核连续三轮都返回同一条有效问题：日常档停在 `Capped`，日志里该拍的 `revise` 条目正好 2 条；全托档入稿且 `passedReview` 是 false。
- 审核请求的消息里包含 `【本场人物卡】` 和草稿，不包含上一拍的草稿。
- `cargo test` 全部通过。

## 不做

- 不改命令、DTO 和前端。
- 不做审核换模型的设置项（审核固定用 `Discuss` 槽位）。
