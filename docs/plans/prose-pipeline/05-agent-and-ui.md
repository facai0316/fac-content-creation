# 05 · 删除旧生成动作与前端

## 目标

后端把生成动作收缩到「讨论」一个，保留改写卡链路，删除被流水线取代的续写、搭设、审核、全能。给草稿页加「从这份草稿提取设定」。前端把聊天栏改为四个并列模式：讨论、日常、偷懒、全托。作战图面板只呈现并承接确认。聊天面板里显示过程卡。

**清理原则**：被新功能取代的代码在本阶段一并删除，不留「停用时返回错误」的兼容分支。每删一处，先把依赖它的测试改为测新行为或删除，不留被跳过的测试。

## 涉及文件

后端：

- 修改 `crates/writers-core/src/commands/mod.rs`、`shared/dto.rs`、`commands/codex.rs`、`commands/codex/tools.rs`
- 修改 `crates/writers-core/migrations/`（新增迁移，见任务 4）与 `store/migrations.rs`
- 修改 `src-tauri/src/lib.rs`
- 修改 `tests/generation.rs`、`tests/codex_tools.rs`、`tests/codex_api.rs`
- 新增 `tests/prose_actions.rs`

前端：

- 修改 `src/components/ChatPanel.tsx`、`src/hooks/useChat.ts`、`src/components/CodexSidePanel.tsx`、`src/pages/DraftsPage.tsx`
- 修改 `src/api/types.ts`、`src/api/client.ts`、`src/stores/editorStore.ts`、`src/stores/proseRunStore.ts`、`src/stores/chapterPlanStore.ts`
- 新增 `src/components/ProseRunView.tsx`

## 任务

### 1. 后端：生成动作只留「讨论」

逐项删除，删完逐项核对没有残留引用：

| 删除项 | 位置 |
|---|---|
| `GenerationAction::Continue`、`Polish`、`Consistency`、`Setup`、`Omni` | `shared/dto.rs` 约 166 至 231 行。枚举只剩 `Chat` 后，`GenerationRequest.action` 字段与 `GenerationResult` 里与动作相关的字段一并删除 |
| `WRITE_SYSTEM`、`REVIEW_SYSTEM`、`SETUP_SYSTEM`、`OMNI_SYSTEM` | `commands/mod.rs` 文件头部；只保留 `CHAT_SYSTEM` |
| `stream_react` 里按动作选系统提示词的分支 | `commands/mod.rs` 约 893 至 918 行 |
| `assemble_tools` 里按动作装配工具的分支 | `commands/mod.rs` 约 1283 至 1360 行，改为固定装配，见任务 2 |
| `continue_writing` 工具 | `commands/codex/tools.rs` 里对应的工具结构体；续写卡的产出分支一并删除 |
| `ModelSlot::Omni` | `shared/dto.rs`；设置页对应的模型选择项同步删除，见任务 4 |
| `ChapterContext` 与消息装配里只被续写、修订用到的字段 | `commands/mod.rs` 第 670 至 794 行一带，逐个确认没有别的使用方再删 |

`src-tauri/src/lib.rs` 的 `generate_stream` 命令签名随 DTO 调整。

### 2. 后端：讨论模式的工具与改写卡

- 讨论模式的工具固定为：全部只读检索工具、正文检索与读取工具、`rewrite_text`。不再按动作分叉。
- `CHAT_SYSTEM` 末尾追加：

  > 作者引用了一段正文并要求润色、改写、换风格或调整这一段时，调用 rewrite_text 提交改写卡，由作者确认后进稿；一轮只提交一张改写卡，提交后不要复述正文。不要用叙述性的回答给出改写结果。

- `rewrite_text` 工具、改写卡的事件（`ai://step` 的 `card`、`card_delta`）、`GenerationCard` 结构体、改写卡的确认逻辑全部保留，不改动行为。
- 改写卡不经过流水线的审核。

### 3. 前端：四个并列模式

`ChatPanel.tsx`：

- `ComposerMode` 改为 `'discuss' | 'daily' | 'lazy' | 'auto'`，`COMPOSER_MODES` 的标签依次是「讨论」「日常」「偷懒」「全托」。只有这一组选择器。
- 选择器沿用现有写法（`SegmentedControl`，`size="sm"`，约第 754 行起），不做下拉框。模式用 `localStorage` 持久化。
- 删除：模式到动作的映射（约 676 至 711 行，含「按选区路由为修订或续写」的逻辑）；header 上的「搭设」「审核」快捷按钮（约 713 至 741 行）。
- 输入框的占位文字按模式变化：
  - 讨论：保持现状。
  - 日常：「写完一段后发送：AI 给出几个走向，你选一个，它接着写」。
  - 偷懒：「说说这一章的要求，也可以留空直接发送；AI 会写完整章，每一拍等你选走向」。
  - 全托：「说说这一章的要求，也可以留空直接发送；AI 会不停顿地写完整章」。

### 4. 前端与存储：收缩模型槽位、提取入口

- `ModelSlot` 删除 `omni`；设置页删掉「全能」的模型选择项。
- 新增迁移 0013（编号顺延，如果 01 的迁移编号有变化以实际为准）：删除模型偏好里槽位为 `omni` 的记录。写法参照 `migrations/0006_app_settings.sql` 里偏好的存储结构，先读它再写。
- 自动提取不再借用 `action` 字符串：`useChat.ts` 里把 `extract` 当作动作的分支（约 458 至 490 行）改成一个独立函数 `extractCodex()`，由每轮对话结束后与章节更新后的两处调用。
- 历史聊天记录里 `action` 为旧值的消息，动作标签统一显示为「对话」；`ACTION_LABEL` 只保留讨论一项。
- 后端：把 `extract_codex`（`commands/codex.rs` 约 1154 行）拆成两层：内部函数 `extract_codex_from_text(book_id, text, source_chapter_id: Option<&str>)`，原命令 `extract_codex` 调用它并传章节正文；新增命令 `extract_codex_draft(book_id, draft_id)`，取草稿正文调用它，`source_chapter_id` 传 `None`。
- 没有来源章节时，提取出的事实的起点与来源章节都记为空，其余校验（原句核对、去重）不变。
- 草稿页（`src/pages/DraftsPage.tsx`）右上角的「和 Agent 讨论」旁增加图标按钮「从这份草稿提取设定」，调用新命令，完成后用 Toast 提示提取出的提案数量。按钮样式与旁边的按钮一致。

### 5. 前端：作战图面板只做呈现与确认

`CodexSidePanel.tsx`：

- 不添加任何生成正文的按钮，也**不保留手动生成与编辑作战卡的入口**：删掉
  「本章意向」输入、「生成作战图」按钮、目标/出场/地点/剧情线/情绪落点
  五个可编辑字段和「保存」按钮。作战卡统一由流水线补卡产出，面板只读呈现。
- 只读呈现：目标、出场人物名、地点、要接的剧情线、情绪落点；有禁令时逐条
  显示；有节拍后，以只读列表显示每一拍：出场人物名、目标、阻碍、离场状态。
- 当前章有运行处于 `awaiting_card` 状态时，面板显示写前检查出的冲突，以及
  一个「确认作战卡，继续写作」按钮，点击后调用
  `proseRunStore.confirmCard(runId)`。按钮旁提示：确认后以当前作战卡继续；
  不想按这张卡写，可在聊天面板停止运行。
- 删除前端对作战卡的手动写入口：`chapterPlanStore` 删掉 `generatePlan` 与
  `saveChapterPlan`（连同 `api/client.ts` 的 `generateChapterPlan` 与
  `saveCodexChapterPlan` 及 mock 实现）；后端 `generate_chapter_plan` /
  `save_codex_chapter_plan` 命令保留（流水线补卡与测试仍在用）。

### 6. 前端：发送逻辑

| 模式 | 行为 |
|---|---|
| 讨论 | 调用 Agent，带上正文引用与草稿引用；要求润色时由 Agent 提交改写卡 |
| 日常 | 不调用 Agent。取打样：编辑器有选区用选区文本，没有选区取正文按换行拆分后最后一个非空段落。调用 `proseRunStore.start(bookId, chapterId, 'daily', sample, 输入框文字, 当前正文)` |
| 偷懒 | 不调用 Agent。调用 `proseRunStore.start(bookId, chapterId, 'lazy', null, 输入框文字, 当前正文)` |
| 全托 | 不调用 Agent。调用 `proseRunStore.start(bookId, chapterId, 'auto', null, 输入框文字, 当前正文)` |

- 三个写作模式下输入框文字是「本章的要求」，可以为空；正文引用、草稿引用不参与发送，发送前清空。
- 所有模式发送后清空输入框；错误用 `showToast` 弹出。

### 7. 前端：过程卡

新组件 `src/components/ProseRunView.tsx`，在 `ChatPanel` 消息列表末尾为当前章节的每个运行渲染一张，按创建时间升序。运行进入终态后仍保留显示，切换章节后不再显示。卡片内容：

- 标题行：档位、「第 N 拍 / 共 M 拍」、状态文字（待确认作战卡 / 选择走向中 / 写作中 / 审核中 / 重写中 / 已入稿 / 待你决定 / 已完成 / 已中止）。
- `awaiting_card`：一句提示「本章作战卡需要你确认，见右侧作战图面板」。
- `choosing`：每个梗概一个按钮；`offPlan` 为 true 的加「偏离计划」标签。下方有可留空的输入框「对下一段的补充」，点选梗概时一并提交。
- 推进中（`drafting`、`reviewing`、`revising`）：显示流式草稿和「停止」按钮。草稿文本来自 `chunksByRun`，新一轮出文开始时清空。
- `capped`：逐条列出审核问题，下面是「照样入稿」「带意见重写」两个按钮，后者旁边一个必填的输入框。
- `landed`、`finished`：显示已入稿的文本；全托档每个 `choice` 条目显示所选梗概，`landed` 条目 `passedReview` 为 false 的拍显示「未通过审核」。
- `blocked`：显示最后一条 `blocked` 日志的原因。

样式遵守项目约定：卡片底色与现有改写卡一致，深色模式用 `--semi-*-8` 30% 透明度；间距和圆角用项目的 token。

### 8. 前端：编辑器联动

- 当前章节有运行处于推进中状态时，正文编辑器设为只读，避免未保存的修改覆盖后台写入。
- 收到带 `chapterContent` 的 `prose://update` 后，调用 `editorStore.replaceContent` 更新正文。
- 切换章节时调用 `loadRuns(chapterId)`；加载到的运行处于推进中状态时调用 `resume(runId)`。

## 验收

- `tests/prose_actions.rs`：讨论模式装配的工具里有 `rewrite_text`、`search_facts`、`grep_text`，没有 `continue_writing`；`extract_codex_draft` 用草稿正文提取出的提案，与用同一份文字作为章节正文提取的结果一致。
- 现有测试里针对续写、搭设、审核、全能的用例已删除或改写；`grep -rnE "continue_writing|WRITE_SYSTEM|REVIEW_SYSTEM|SETUP_SYSTEM|OMNI_SYSTEM|ModelSlot::Omni" crates src-tauri src` 没有结果。
- 在仓库根目录运行：`cargo test` 全部通过；`npm run build` 通过；`npm run lint` 零警告；`npx astryx doctor --built dist` 不报错。
- 手工检查：
  1. 模式选择器是「讨论、日常、偷懒、全托」四项，样式与原模式选择器相同。
  2. header 上没有「搭设」「审核」按钮。
  3. 讨论模式：引用一段正文，输入「帮我润色这段」，出现改写卡，点确认后正文被替换。
  4. 旧聊天记录里的续写卡、改写卡仍正常显示，改写卡仍可确认。
  5. 草稿页：点「从这份草稿提取设定」，提案收件箱出现从草稿提取的设定。
  6. 设置页没有「全能」的模型选择项。
  7. 日常模式：选一段文字后发送，出现 3~5 个梗概按钮；点一个后出现流式草稿，随后正文末尾出现这段文字。
  8. 偷懒模式：输入框留空发送，每拍停下来等选择。本章没有作战卡且补出的卡有冲突时，运行停下，作战图面板出现冲突和确认按钮。
  9. 作战图面板没有「生成作战图」按钮、意向输入与可编辑字段；只读显示作战卡内容。
  10. 全托模式：发送后不等选择，写完整章，过程卡上能看到每一拍选的梗概。
  11. 推进过程中编辑器无法输入，结束后恢复，自动保存正常。

## 不做

- 原位重写、回滚（06 做）。
- 不清理设定集 2.0 迁移留下的旧文风条目（文风页「未迁移的文风条目」）：那是设定集 2.0 既定的交接方式，由作者处理完后另行移除旧表。
