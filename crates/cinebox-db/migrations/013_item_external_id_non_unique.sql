-- 同一部影片可能对应多个文件条目（重复副本、分段文件等），应允许它们绑定同一个外部 ID。
-- 取消影片外部 ID 的全局唯一约束，仅保留普通索引用于查询；人物外部 ID 的唯一约束保持不变。
DROP INDEX IF EXISTS uq_extid_item;
CREATE INDEX IF NOT EXISTS idx_extid_item_value ON external_id (provider, value) WHERE item_id IS NOT NULL;