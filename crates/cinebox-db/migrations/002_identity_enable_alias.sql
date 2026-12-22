-- 002：影片标识名、媒体库启用开关、人物别名查找

-- 标识名：将来刮削时使用的标准名称。默认取主视频文件名（不含扩展名），可编辑，扫描不覆盖。
-- 现有影片的默认值由 Db::open 在迁移后回填（SQLite 没有取文件名的函数）。
ALTER TABLE item ADD COLUMN scrape_name TEXT;

-- 媒体库启用开关：禁用的库不参与浏览、搜索、统计与"扫描全部"，数据保留
ALTER TABLE library ADD COLUMN enabled INTEGER NOT NULL DEFAULT 1;

-- 扫描时按别名匹配人物
CREATE INDEX idx_person_alias_name ON person_alias (name COLLATE NOCASE);
