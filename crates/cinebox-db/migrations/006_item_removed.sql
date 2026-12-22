-- 006：软移除影片（不删除硬盘文件，重新扫描也不会重新导入）
ALTER TABLE item ADD COLUMN removed INTEGER NOT NULL DEFAULT 0;