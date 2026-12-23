# ADR 0002：设定提案的入库去重（pending 队列归一键判重）

- 状态：已接受（2026-12-23）
- 关联代码：`crates/writers-core/src/commands/codex.rs`（proposal_dup_key / insert_proposal_record / InsertOutcome）、`crates/writers-core/tests/codex.rs`（proposal_ingestion_dedupes_pending_duplicates）
- 关联决策：ADR 0001（检验前置）——本闸口是同一入库点的扩展，不是替代

## 背景

提案有两条互相独立的入库线，跑在同一份内容上：

1. **chat 线**：讨论/搭设的 react 循环里，Agent 调用 `propose_codex` 主动提交；
2. **extract 线**：回复结束后前端「自动提取兜底」（useChat）对章节正文 + 回复内容再跑一次
   `extract_codex`。

实测（codex_proposal 时间线）：chat 提交一批提案后，extract 线在数秒后把相同实体/条目/关系
原样再提一遍，导致「待确认」面板出现成对重复卡。

原有去重只有一处：entity 提案对**已确认实体**做别名匹配（`duplicate_of`）。它不查 pending
队列，也不覆盖 entry/relation/event。

## 决策

在 `insert_proposal_record`（ADR 0001 确立的唯一入库闸口）上追加 **pending 队列归一键去重**：

- 归一键（`proposal_dup_key`）：
  - entity：`name`（trim + 小写）
  - entry：`entityName` + `title`
  - relation：无序端点对 `{from,to}` + `relation`（交换 from/to 视为同一条）
  - event：`entityName` + `title`
- 与任一 **pending** 提案键相同 → 不入库，返回 `InsertOutcome::Duplicate(已有id)`；
- **已确认/已丢弃的历史提案不参与比对**：被丢弃的设定之后重新提出是合理的（语境变化）；
- 按来源分流处理：
  - chat 工具：返回 `{"ok": true, "duplicate": true, ...}` 回执（不是错误），模型不会
    当失败反复重试（max_steps 提到 200 后这点尤其重要）；
  - extract：单条静默跳过，不毁整轮提取（与 Validation 拒绝同路径）；
- 工具描述注明「相同内容的提案会被自动去重」，作为轻量提示词引导的补充；
- **提示词拼入待确认清单**（`pending_proposals_block`）：chat（react system）与 extract
  （提取 prompt）都拼入【当前待确认提案】清单——逐条「实体/条目/关系/事件」摘要（单条截断
  60 字、上限 30 条），空队列时明确说「当前还没有待确认提案」；两条线的提示词都附「清单里
  已有的内容不要重复提交」引导。清单只是引导，去重闸口仍是权威兜底。

## 被否方案

- **仅靠提示词引导（不注入清单、只写"不要重复"）**：extract 提示词看不到待确认队列，
  两条线互不知情，模型「答应不重复」不可验证、不可靠，否决。最终方案里的引导都建立在
  真实注入清单之上，配合去重闸口兜底。
- **语义去重（embedding 相似度）**：需要引入向量模型与阈值调参，存在误杀相似但确实不同的
  设定的风险；当前量级（单书提案数十条）下归一键已覆盖实测的全部重复形态，成本收益不成立。
  若未来出现「同名异义」的系统性误判再评估。
- **前端跳过自动提取**（当回复里已有 propose_codex 调用时不跑 extract）：省一次 LLM 调用，
  但章节正文可能包含回复未覆盖的设定，跳过有漏提风险；入库去重已解决重复问题，前端兜底网
  保留。

## 后果

- 待确认队列不再出现成对重复卡；确认动作与队列一一对应。
- 去重按归一键是精确匹配：换一种措辞描述同一实体仍会入队（语义层去重留给未来）。
- 提取路径的重复项跳过是静默的：用户不会感知 extract 被闸掉了多少条；如需可观测可后续加
  日志（工具失败日志已在 ADR 之前的会话接入）。
