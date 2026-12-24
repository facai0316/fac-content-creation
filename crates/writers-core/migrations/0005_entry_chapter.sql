-- 0005_entry_chapter：条目区间化。
-- 条目与关系同构：from_chapter 起生效，to_chapter（含）后过期；
-- 身份/状态类条目随剧情推进时，变更 = 关旧行 + 开新行，旧描述保留为历史。

ALTER TABLE codex_entry ADD COLUMN from_chapter INTEGER NOT NULL DEFAULT 0;
ALTER TABLE codex_entry ADD COLUMN to_chapter INTEGER;
