# 06 · 原位重写、回滚与恢复

## 目标

补齐三个能力：日常档对最近一拍提修改意见后的原位重写；全托档回滚到某一拍重写；应用重启后未完成的运行能继续。

## 涉及文件

- 修改 `crates/writers-core/src/commands/prose/mod.rs`、`context.rs`、`store/prose_run.rs`
- 修改 `src-tauri/src/lib.rs`
- 修改 `src/components/ProseRunView.tsx`、`src/stores/proseRunStore.ts`、`src/api/types.ts`、`src/api/client.ts`
- 新增 `crates/writers-core/tests/prose_revise_rollback.rs`

## 任务

### 1. 原位重写：`revise_last_beat(book_id, chapter_id, feedback)`

只针对日常档。做法是新建一次运行，复用推进循环，不另写一条生成路径：

1. 找到本章最近一条日常档运行，它必须有 `last_inserted_text`，否则返回 `Validation("没有可以重写的段落")`。
2. 读出章节正文。`last_inserted_text` 必须在正文里逐字出现，否则返回 `Validation("这段文字已被手动修改，无法原位重写")`。出现多次时取最后一次出现的位置。
3. 新建一条运行：`tier = "daily"`，`sample_text` 为空，`beat_index` 取原运行的 `beat_index`，卡快照沿用原运行的，日志第一条是 `choice`（`{ reviseOfRunId, feedback }`），状态 `Drafting`。
4. 新运行的出文在原装配内容之外多带两块：`【修改意见】`（反馈）与 `【上一稿】`（`last_inserted_text`）。
5. 新运行进入 `Landed` 时走另一条入稿路径：用新文本替换第 2 步定位到的那一段，而不是追加到末尾。`prose_run.rs` 加一个查询「是否原位重写」的判断：日志第一条 `choice` 有 `reviseOfRunId` 即是。
6. 新运行停在 `Capped` 时不动正文，由作者在过程卡上决定：照样替换，或带意见再重写。

前端：日常档运行处于 `landed`、`finished` 且没有带「未通过审核」标记时，过程卡下方显示「提修改意见」的输入框与发送按钮。

### 2. 回滚：`rollback_prose_run(run_id, to_beat)`

- 只允许全托档，状态必须是 `Finished` 或 `Blocked`，`to_beat` 小于节拍总数，否则返回 `Validation`。
- 从日志里取出节拍序号不小于 `to_beat` 的全部 `landed` 条目，按顺序拼出文本；每两条之间按入稿时的规则补一个空行。
- 章节正文必须以这段拼接文本结尾，否则返回 `Validation("正文已被手动修改，无法回滚")`。
- 截掉这段文本及其前面的空行，写回正文。
- 更新运行：`beat_index = to_beat`，状态改为 `Choosing`，`last_inserted_text` 改为上一拍的入稿文本（`to_beat` 为 0 时置空），追加一条 `rollback`（`{ toBeat }`），保存后 `spawn_prose_advance`。

回滚后从 `to_beat` 起重新生成梗概并继续全托推进，不会停下来等待。

前端：全托档运行处于 `finished`、`blocked` 时，过程卡上每一拍的旁边显示「从这里重写」按钮，点击后弹确认框说明之后的几拍会被撤掉。

### 3. 恢复

- 应用启动或切换章节后，`loadRuns` 发现处于推进中状态的运行就调用 `resume`（05 已接入）。本阶段要验证它确实能从头重写当前拍，并且不会重复入稿：上一轮在入稿前中断时，日志里可能已有一条 `draft`，恢复后会产生第二条 `draft`，入稿只用最近一条。
- 中断时如果发生在「写入正文之后、更新运行记录之前」，会出现正文已入稿而运行记录仍是 `Reviewing` 的情况，恢复后会把这一拍写两遍。避免办法：入稿的两步放在同一个数据库事务里完成（`store.with_conn` 里开事务，同时更新章节正文与运行记录）。核对 03 的入稿实现，不在一个事务里的改成这样。

### 4. 取消入口

过程卡在推进中状态显示的「停止」按钮调用 `proseRunStore.cancel(runId)`。运行进入 `Blocked` 后编辑器恢复可编辑。

## 验收

`tests/prose_revise_rollback.rs` 至少覆盖：

- 原位重写：新文本替换了原段落，原段落不再出现在正文里，段落之前与之后的内容不变。
- 原段落被手动改动过时返回 `Validation`，正文不变。
- 原位重写停在 `Capped` 时正文不变。
- 回滚：三拍全托运行回滚到第 1 拍后，正文只剩第 0 拍的文本，运行状态是 `Choosing`，`beat_index` 是 1，推进后继续写完。
- 正文末尾与记录不一致时回滚返回 `Validation`。
- `cargo test` 全部通过；`npm run build` 通过。

手工检查：

1. 全托写完一章后点第 2 拍的「从这里重写」，确认后该拍及之后的文字被撤掉并重新生成。
2. 生成中途关闭应用再打开，运行继续并写完，正文里没有重复的段落。
3. 生成中途点「停止」，运行显示「已中止」，编辑器恢复可编辑。

## 不做

- 不做决策日志的回放界面（ADR 列为后续演进）。
