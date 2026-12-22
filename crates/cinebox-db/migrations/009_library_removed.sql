-- 移除媒体库改为软删除（保留元数据）时使用；彻底清除元数据时才真正删除 library 行
ALTER TABLE library ADD COLUMN removed INTEGER NOT NULL DEFAULT 0;
CREATE INDEX IF NOT EXISTS idx_library_removed ON library(removed);