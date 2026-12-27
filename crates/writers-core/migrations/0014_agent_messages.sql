-- ADR 0008：写作三模式回归 Agent 主导。
-- prose_runs 新增 agent_messages：Agent turn 的消息历史（JSON 数组），
-- 作者操作触发下一个 turn 时从它恢复上下文。
ALTER TABLE prose_runs ADD COLUMN agent_messages TEXT NOT NULL DEFAULT '[]';
