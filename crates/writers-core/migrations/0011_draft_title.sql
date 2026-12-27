-- 0011_draft_title：草稿标题独立成列。不再用正文首行充当标题；
-- 存量草稿默认空标题，界面显示「未命名草稿」，作者点击标题可补填。

ALTER TABLE draft ADD COLUMN title TEXT NOT NULL DEFAULT '';
