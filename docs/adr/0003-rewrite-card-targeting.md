# ADR 0003：改写卡的三种定位方式（锚点 / 行号 / 整章）

- 状态：已接受（2026-12-24）
- 关联代码：`crates/writers-core/src/commands/mod.rs`（CardTool / parse_card_input / WRITE_SYSTEM）、`crates/writers-core/src/shared/events.rs`（GenerationCard）、`src/api/types.ts`、`src/stores/editorStore.ts`（replaceLines / replaceContent）、`src/hooks/useChat.ts`（confirmCard）、`src/components/GenerationCardView.tsx`

## 背景

改写卡（rewrite_text 工具）原设计只支持一种定位：模型给 `anchor` 原文片段，前端确认时
`content.indexOf(anchor)` 精确匹配替换；找不到锚点退化为追加到末尾。

两个实际问题：

1. 模型转述锚点时常带省略、空白差异，长片段几乎必然匹配失败，改写退化成「追加到末尾」，
   作者得到的是旧文本后面拼新文本，而不是替换。
2. 整章重写（换风格、统一人称、大规模修订）没有表达方式——模型只能把整章塞进 anchor 或
   干脆用续写卡，语义错位。

## 决策

`rewrite_text` 增加**定位方式三选一**，优先级为整章 > 行号 > 锚点：

- `anchor`（原有）：文本精确匹配替换；找不到仍退化为追加。
- `start_line` / `end_line`：按行号区间替换（含端点，从 1 计）。行号沿用项目既有口径——
  `grep_text`、`read_text` 与引用块「第x章 第x行」同源（正文按 `\n` 拆行），模型定位正文
  用的就是这套行号，不需要引入新的坐标系。
- `whole_chapter = true`：整章替换，`text` 为整章新正文，确认后直接覆盖当前草稿。

执行侧配套：

- 载荷字段（events.rs `GenerationCard`，serde camelCase）：`start_line` / `end_line` /
  `whole_chapter`，`#[serde(default)]` 保证旧事件/历史消息兼容。
- 前端 `editorStore` 新增 `replaceLines`（越界钳回现有行数——行号是生成时刻快照，作者
  确认前可能已编辑正文）与 `replaceContent`；`confirmCard` 按上述优先级分流。
- 卡片文案按定位方式区分：「整章替换」「替换第 x～y 行」「替换进正文」，让作者确认前
  明确知道写入范围。
- 整章替换属高危覆盖，仅由模型显式声明 `whole_chapter=true` 触发，前端不做「相似度猜测」。

## 被否方案

- **模糊/归一化锚点匹配**（去空白、忽略省略号再 indexOf）：能救一部分失配，但匹配结果
  与作者意图可能错位且不可预期，静默替换错位置比退化追加危害更大，否决；行号定位是
  模型可自证坐标的可靠路径。
- **段落号定位**：与既有行号口径重复，两套坐标并存只会增加模型出错面，否决。
- **服务端落正文**：违背「提交卡由作者确认才进稿件」的既有边界（卡片只是待确认载荷），
  否决。

## 后果

- 整章重写与段落级修订有了正确表达，锚点失配不再被迫走「追加」假替换。
- 行号替换继承引用块口径，模型在 grep/read → 改写链路里坐标自洽。
- 行号是快照语义：作者确认前大幅编辑正文可能替换到偏移位置，由卡片文案中的行号提示
  让作者自行判断；不引入「确认前重校验」的复杂度。
- 历史消息里的旧卡片（无新字段）反序列化为空值，走原有锚点分支，行为不变。
