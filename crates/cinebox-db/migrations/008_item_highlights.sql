-- 008：电影高光时刻（毫秒时间点）
CREATE TABLE item_highlight (
  id         INTEGER PRIMARY KEY,
  item_id    INTEGER NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  time_ms    INTEGER NOT NULL CHECK (time_ms >= 0),
  created_at INTEGER NOT NULL
);

CREATE INDEX idx_item_highlight_item ON item_highlight(item_id, time_ms);