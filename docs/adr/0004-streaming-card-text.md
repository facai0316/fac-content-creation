# ADR 0004：卡片正文流式预览（工具入参增量通道）

- 状态：已接受（2026-12-24）
- 关联代码：`crates/writers-core/src/llm/mod.rs`（ModelGateway::chat_stream 新回调）、`crates/writers-core/src/llm/genai.rs`（ToolCallChunk 透传）、`crates/writers-core/src/agent/mod.rs`（ToolCallDelta 事件 + call_id 聚合）、`crates/writers-core/src/commands/mod.rs`（extract_partial_string / card_delta 节流）、`src/hooks/useChat.ts`（applyStep 流式卡片）、`src/components/GenerationCardView.tsx`

## 背景

续写/改写卡的正文是工具入参 JSON 的一部分，而 react 循环在每轮结束时才拿到完整的
`ChatResponse.tool_calls`——整章文本必须全部生成完卡片才出现，大文本等待感明显。

两条候选路线（ADR 0003 之后提出）：

- **方案 A**：网关透传工具入参的流式增量，前端从半截 JSON 里增量抽取正文；
- **方案 B**：卡片正文改走正文流通道（改写卡两阶段：先提交定位参数，再流式输出正文）。

已用 mock SSE 探针实测（genai 0.7.7）：`ChatStreamEvent::ToolCallChunk` 在 openai 兼容
适配器上逐段到达，且 `capture_tool_calls` 开启时每个 chunk 的 `fn_arguments` 是**截至
目前的累计入参 JSON 字符串**，轮末 `End` 事件仍携带完整合法 JSON。

## 决策

采用**方案 A**（协议不动，增量旁路）：

- **网关层**：`ModelGateway::chat_stream` 增加 `on_tool_args(call_id, name, args_so_far)`
  回调；genai 适配把 `ToolCallChunk` 的累计入参原样转发。默认实现为空操作——不支持
  入参流式的供应商自然退化为现状（整卡到达），同一代码路径无需分支。
- **agent 层**：新增 `AgentStreamEvent::ToolCallDelta`；增量按 `call_id` 聚合（供应商
  首个增量可能不带工具名），具名后才转发。
- **commands 层**：只对卡片工具（continue_writing / rewrite_text）处理增量，用
  `extract_partial_string` 从累计 JSON 里增量抽取 `text` 字段的已解码内容；按
  「每 24 字或 150ms」节流后外发 `AgentStep(kind = "card_delta")` 事件（card.text 为
  部分正文，全量下发、前端原地替换——与 thinking 步骤同一模式）。
- **前端**：`applyStep` 收到 card_delta 时原地更新最后一张 streaming 卡；终卡
  （kind = "card"）到达时整卡替换定型。streaming 卡隐藏确认按钮（状态提示「生成中，
  完成后可确认…」，徽标呼吸闪烁）；流结束/出错/历史加载时统一清 streaming 标志，
  中断留下的部分正文恢复按钮，作者可确认或丢弃。
- 完整入参的权威来源始终是轮末 `ToolCall` 事件的 JSON——流式预览仅供展示，不参与
  确认时的写入逻辑，两套解析互不依赖。

## 被否方案

- **方案 B（正文走流 + 两阶段定位）**：供应商无关，但改写卡多一次模型往返、需要
  「卡片正文模式」状态机与提示词改造，react 循环语义变化大；方案 A 已被探针证实可行，
  且对不支持入参流式的供应商可自然退化，否决（若未来主力供应商砍掉入参流式可重启评估）。
- **前端逐条渲染全部增量**：事件洪水导致大文本高频重渲染；后端节流（24 字/150ms）
  + 前端既有 80ms 帧合并缓冲两级削峰后仍平滑，逐条方案否决。
- **增量结果参与确认写入**：半截 JSON 的抽取只是预览，正文写入必须以完整 JSON 为准，
  否决任何「用预览结果落正文」的设计。

## 后果

- 支持入参流式的供应商（openai 兼容系、anthropic）下，卡片正文边生成边可见，
  大文本等待感消除；不支持的供应商行为与现状一致。
- `extract_partial_string` 按首个 `"text"` 键匹配起读，正文值内出现同名字面量的
  极端情形可能抽错预览——仅影响预览准确性，终卡定型后自愈，接受。
- gemini / ollama 适配器的 functionCall 整段到达，这些供应商下无流式效果（退化路径）。
- 流式中断（取消/出错/刷新）留下部分正文卡片：清 streaming 标志后按钮恢复，
  部分正文可确认——与「中断保留已生成内容」的既有语义一致。
