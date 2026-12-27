-- 0013_drop_omni_slot：生成动作收缩到「讨论」后，删除「全能」模型槽位（ADR 0007）。
-- 模型偏好按 default_model.<slot> 单键存于 app_settings（结构见 0006），
-- 这里只清理 omni 槽位的遗留记录；讨论/码字/提取的偏好不受影响。
DELETE FROM app_settings WHERE key = 'default_model.omni';
