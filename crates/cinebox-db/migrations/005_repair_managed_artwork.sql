-- 005：修复托管图片被误判为损坏的问题。
-- 之前的图片分析任务用相对路径打开数据目录里的图片，找不到文件，于是把刮削下载的、用户添加的图片都标成了损坏，
-- 并把它们从主海报 / 主背景 / 人物头像里撤下。这里清除这些错误标记，让图片任务重新分析，并恢复主图。

UPDATE artwork SET analyze_error = NULL, thumbs_ready = 0
WHERE storage = 'managed' AND analyze_error IS NOT NULL;

UPDATE item SET poster_id = (
  SELECT a.id FROM artwork a WHERE a.item_id = item.id AND a.type = 'poster' AND a.hidden = 0 AND a.analyze_error IS NULL
  ORDER BY a.is_primary DESC, a.sort_order, a.id LIMIT 1)
WHERE poster_id IS NULL;

UPDATE item SET backdrop_id = (
  SELECT a.id FROM artwork a WHERE a.item_id = item.id AND a.type = 'backdrop' AND a.hidden = 0 AND a.analyze_error IS NULL
  ORDER BY a.is_primary DESC, a.sort_order, a.id LIMIT 1)
WHERE backdrop_id IS NULL;

UPDATE person SET photo_id = (
  SELECT a.id FROM artwork a WHERE a.person_id = person.id AND a.type = 'profile' AND a.hidden = 0 AND a.analyze_error IS NULL
  ORDER BY a.is_primary DESC, a.sort_order, a.id LIMIT 1)
WHERE photo_id IS NULL;
