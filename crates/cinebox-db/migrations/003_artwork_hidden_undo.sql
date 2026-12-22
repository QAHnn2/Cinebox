-- 003：图片隐藏、撤销记录

-- 视频旁的本地图片不能删除文件，"删除"改为隐藏；扫描时保持隐藏状态
ALTER TABLE artwork ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;

-- 撤销栈：每次用户编辑记录一条"反向操作"，Ctrl+Z 依次回退。只保留最近 100 条
CREATE TABLE undo_log (
  id          INTEGER PRIMARY KEY,
  label       TEXT    NOT NULL,   -- 显示给用户，如"编辑《大都会》"
  inverse     TEXT    NOT NULL,   -- JSON：[{ "method": "...", "args": {...} }]，按顺序执行即可还原
  created_at  INTEGER NOT NULL
);
