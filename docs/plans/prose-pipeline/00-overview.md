# 写作流水线 · 总览

决策依据：`docs/adr/0007-battle-card-prose-pipeline.md`。动手前通读该 ADR，本目录只补充实现细节，不改变它的任何决定。本目录按阶段拆成多份计划，每份可以单独喂给编码 Agent。

## 目标

把「AI 直接写正文」换成「结构化作战卡 → 可暂停的写作流水线」，提供日常 / 偷懒 / 全托三档。流水线里的审核以四个质量问题为标准：张冠李戴、逻辑混乱、不合时宜的金句、剧情发散。

## 阶段顺序

| 序号 | 文档 | 内容 | 依赖 |
|---|---|---|---|
| 01 | `01-data-model.md` | 迁移 0012、作战卡加节拍与禁令、生成作战卡时产出节拍 | 无 |
| 02 | `02-run-store.md` | 运行记录的存储、状态机、日志、推进互斥、命令与事件的骨架 | 01 |
| 03 | `03-outlines-draft.md` | 上下文装配、梗概生成、出文、代码检查、入稿 | 02 |
| 04 | `04-review-revise.md` | 模型审核、修订、达上限后的处理 | 03 |
| 05 | `05-agent-and-ui.md` | 删除续写、搭设、审核、全能四条旧链路，保留改写卡；草稿提取入口；聊天栏四个并列模式；作战图面板的呈现与确认；过程卡 | 04 |
| 06 | `06-revise-rollback.md` | 原位重写、全托回滚、取消入口、重启后的恢复 | 05 |
| 07 | `07-validation.md` | 用真实模型按 ADR 的验收标准逐条验证 | 06 |

每个阶段完成后必须通过该文档的验收，再进入下一阶段。

## 全程约定

- 表名、字段名、状态名、命令名以 ADR 0007 和 `01-data-model.md`、`02-run-store.md` 为准，后面的文档只引用不重复定义。
- 后端新代码的位置：
  - 数据访问在 `crates/writers-core/src/store/prose_run.rs`，作战卡的数据访问仍在 `store/codex/plan.rs`。
  - 业务在 `crates/writers-core/src/commands/prose/` 目录下，按 `mod.rs`（状态机与推进）、`prompts.rs`（提示词常量）、`context.rs`（上下文装配）、`outlines.rs`（梗概）、`review.rs`（审核与修订）拆分。
  - Tauri 命令在 `src-tauri/src/lib.rs`，登记到 `generate_handler!` 的列表里（现有列表在 `generate_stream,` 一带）。
- 前端：状态放 `src/stores/proseRunStore.ts`；过程卡组件是 `src/components/ProseRunView.tsx`；类型加在 `src/api/types.ts`，调用加在 `src/api/client.ts`。
- 新增迁移只追加，编号递增，同时在 `crates/writers-core/src/store/migrations.rs` 的 `MIGRATIONS` 里登记。
- 后端命名用 snake_case，DTO 用 camelCase（`#[serde(rename_all = "camelCase")]`），与现有代码一致。前端字段名必须与 DTO 一致。
- 需要调模型的函数都接收 `gateway: &dyn ModelGateway` 参数，不自己创建网关。测试用假网关喂脚本化的回复，不打真实网络。现有测试没有 vitest，前端的验证靠构建和手工检查。
- 每次模型调用结束后按 `generate_stream` 的做法记录用量（`commands/mod.rs` 里的 `record_usage`）。
- 应用内的错误一律用 Toast 弹出，不写 `console.error` 了事。
- **清理原则**：被新功能取代的旧代码在同一个阶段删除，不留「停用时返回错误」的兼容分支，也不保留只为旧数据服务且无法操作的路径。当前 `npm run lint` 有 14 条警告，全部在 `src/hooks/useChat.ts`；05 会重写这个文件的大部分，完成后要求零警告。
- 界面遵守 `AGENTS.md`：不用裸 `<div>` 做布局，不用硬编码的颜色和像素，按钮等控件先查 `npx astryx component <Name>`。

## 完成后的整体状态

- 作者的日常循环：写约 100 字，在 3~5 个梗概里点一个，流水线写完一拍并审核通过后自动入稿，然后继续写或提修改意见。
- 偷懒：切到偷懒模式发送，整章按节拍生成，每拍停下来选梗概、写补充。
- 全托：切到全托模式发送，不停顿地写完整章，每个选择都有记录，可以回滚到某一拍重写。
- 生成与共创的入口只有聊天栏的四个模式（讨论、日常、偷懒、全托）；作战图面板只呈现当前章的作战卡，并承接需要作者确认的卡。
- 主 Agent 不再产出正文，也不产卡；设定集提案仍由作者确认。
