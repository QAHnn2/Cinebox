-- 004：刮削器配置、影片刮削状态

-- 刮削器实例。同一类型可以有多个（例如不同语言、不同代理）。priority 越小越优先
CREATE TABLE scraper (
  id          INTEGER PRIMARY KEY,
  kind        TEXT    NOT NULL,              -- imdb，将来还有插件提供的类型
  name        TEXT    NOT NULL,
  enabled     INTEGER NOT NULL DEFAULT 1,
  priority    INTEGER NOT NULL DEFAULT 0,
  settings    TEXT    NOT NULL DEFAULT '{}', -- 刮削器自己的设置（语言等）
  http        TEXT    NOT NULL DEFAULT '{}', -- 代理、超时、请求间隔；代理密码不在这里，存系统凭据管理器
  created_at  INTEGER NOT NULL
);

INSERT INTO scraper (kind, name, enabled, priority, settings, http, created_at)
VALUES ('imdb', 'IMDb', 1, 1, '{"language":"zh-CN","castLimit":15,"imageLimit":8}', '{}', 0);

-- 刮削状态，用于筛选：none 未刮削 / success 成功 / failed 失败（找不到或出错）
ALTER TABLE item ADD COLUMN scrape_state TEXT NOT NULL DEFAULT 'none'
  CHECK (scrape_state IN ('none', 'success', 'failed'));
ALTER TABLE item ADD COLUMN scraped_at INTEGER;
-- 成功时为数据来源（如 "IMDb"），失败时为原因
ALTER TABLE item ADD COLUMN scrape_note TEXT;
CREATE INDEX idx_item_scrape ON item (kind, scrape_state);
