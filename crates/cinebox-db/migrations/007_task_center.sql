-- 007：任务中心。统一记录后台批量任务与普通操作任务
CREATE TABLE task (
  id           INTEGER PRIMARY KEY,
  kind         TEXT    NOT NULL,                -- scan / scrape / probe / artwork / movie.rename / movie.remove ...
  category     TEXT    NOT NULL DEFAULT 'system', -- library / scrape / edit / maintenance ...
  title        TEXT    NOT NULL,
  status       TEXT    NOT NULL DEFAULT 'queued', -- queued | running | succeeded | failed | cancelled
  phase        TEXT    NOT NULL DEFAULT '',      -- 当前阶段 / 正在做什么
  message      TEXT,                             -- 补充说明（如 成功 3，失败 1）
  done         INTEGER NOT NULL DEFAULT 0,
  total        INTEGER NOT NULL DEFAULT 0,       -- 0 表示无法估算总量
  percent      REAL,                             -- 0-100，无法估算时为 NULL
  cancellable  INTEGER NOT NULL DEFAULT 0,
  error        TEXT,
  meta         TEXT    NOT NULL DEFAULT '{}',    -- JSON 附加信息
  created_at   INTEGER NOT NULL,
  started_at   INTEGER,
  finished_at  INTEGER,
  updated_at   INTEGER NOT NULL
);

CREATE INDEX idx_task_created ON task(created_at DESC, id DESC);
CREATE INDEX idx_task_status ON task(status);