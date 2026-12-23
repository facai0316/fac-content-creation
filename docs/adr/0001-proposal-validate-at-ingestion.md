# ADR 0001：设定提案的检验前置（入库前校验与归一）

- 状态：已接受（2026-12-23）
- 关联代码：`crates/writers-core/src/commands/codex.rs`（normalize_and_validate / insert_proposal_record / materialize）、`crates/writers-core/src/shared/dto.rs`（CodexProposalPayload serde）

## 背景

提案（proposal）是 AI 产出的待确认数据：提取（extract_codex）与对话工具（propose_codex）把
`CodexProposalPayload` 写入 `codex_proposal` 队列，用户在右栏「提案」页签逐条确认后由
`materialize` 物化进正式表。

原设计把合法性校验放在**确认时**（物化阶段 validate_enum / 必填校验），产生两个实际问题：

1. LLM 会把枚举写成中文或大小写变体（实测：`category: "人物"`）。不合格数据进入待确认队列，
   用户点「确认入库」才报错「未知实体类别：人物」，且错误曾被前端 `void` 静默吞掉——表现为
   「点了没反应」。
2. 队列里存在根本无法确认的死数据，确认动作不是状态翻转而是可能失败的物化，心智模型混乱。

## 决策

采用**入库前校验 + 归一**（检验前置）：

- `normalize_and_validate` 作为唯一闸口，在 `insert_proposal_record`（extract 与 chat 两条
  入库路径共用）执行：
  - 枚举归一：中文别名表（人物→character、势力→faction 等）、大小写变体、kind 空值给默认
    （entry→note、relation→social、event→custom）；
  - 严格拒绝：归一后仍不在枚举内的值、必填字段为空，直接返回 Validation 错误——AI 工具会
    收到明确错误并重试，提取路径单条跳过不毁整轮；
  - 修剪空白、别名去重。
- 待确认队列里只存合格数据，确认时的物化必然成功（枚举层面），物化入口保留同一道闸作
  防御性复用（兜住存量不合格数据）。
- 前端确认/丢弃失败通过 Toast 显式上报（ProposalSidePanel）。

## 被否方案

- **预入库 + 状态翻转**（提案直接写正式表，确认只把 candidate 翻成 active）：确认变成 O(1)
  状态翻转，但需要新状态语义、所有读取路径（注入预览、图谱、搜索、时间线）过滤未启用数据、
  条目/关系/事件按名字引用实体需提前解析 id，改动面大、收益不明确，否决。
- **仅在确认时宽容归一**（把中文枚举静默映射成默认值）：掩盖数据质量问题，用户看到的候选卡
  与入库结果可能不一致，否决。

## 后果

- 提案数据在入库时即为「所见即所得」的合格形态，确认交互可信。
- LLM 偶发的不规范枚举由别名表消化；超出别名表的写法在创建时即报错，Agent 可即时自纠，
  不会污染队列。
- 存量数据（如已存在的 `category: "人物"` 待确认提案）在确认时经同一闸口归一，可正常入库。
- 若未来演进为「预入库 + 状态翻转」，本闸口逻辑可整体迁移到预入库阶段，不作废。
