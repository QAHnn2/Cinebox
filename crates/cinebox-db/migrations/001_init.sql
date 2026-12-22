-- Cinebox 初始结构。说明见 docs/04-数据模型.md
-- 约定：时间戳为 Unix 毫秒；日期为 TEXT（YYYY / YYYY-MM / YYYY-MM-DD）

CREATE TABLE library (
  id          INTEGER PRIMARY KEY,
  name        TEXT    NOT NULL,
  kind        TEXT    NOT NULL CHECK (kind IN ('movie', 'series', 'mixed')),
  settings    TEXT    NOT NULL DEFAULT '{}',
  sort_order  INTEGER NOT NULL DEFAULT 0,
  created_at  INTEGER NOT NULL
);

CREATE TABLE library_folder (
  id             INTEGER PRIMARY KEY,
  library_id     INTEGER NOT NULL REFERENCES library(id) ON DELETE CASCADE,
  path           TEXT    NOT NULL UNIQUE,
  is_network     INTEGER NOT NULL DEFAULT 0,
  watch_enabled  INTEGER NOT NULL DEFAULT 1,
  last_scan_at   INTEGER
);

CREATE TABLE item (
  id                 INTEGER PRIMARY KEY,
  uid                TEXT    NOT NULL UNIQUE,
  kind               TEXT    NOT NULL CHECK (kind IN ('movie', 'series', 'season', 'episode')),
  parent_id          INTEGER REFERENCES item(id) ON DELETE CASCADE,
  library_id         INTEGER NOT NULL REFERENCES library(id) ON DELETE CASCADE,

  title              TEXT    NOT NULL,
  original_title     TEXT,
  sort_title         TEXT,
  tagline            TEXT,
  overview           TEXT,

  year               INTEGER,
  release_date       TEXT,
  end_date           TEXT,
  runtime_min        INTEGER,
  content_rating     TEXT,
  original_language  TEXT,
  status             TEXT,
  season_number      INTEGER,
  episode_number     INTEGER,

  rating             REAL,
  poster_id          INTEGER REFERENCES artwork(id) ON DELETE SET NULL,
  backdrop_id        INTEGER REFERENCES artwork(id) ON DELETE SET NULL,
  logo_id            INTEGER REFERENCES artwork(id) ON DELETE SET NULL,
  best_video_height  INTEGER,
  hdr_format         TEXT,
  total_size         INTEGER,
  online_file_count  INTEGER NOT NULL DEFAULT 0,
  pinyin             TEXT,

  match_state        TEXT    NOT NULL DEFAULT 'unmatched' CHECK (match_state IN ('unmatched', 'auto', 'confirmed')),
  locked_fields      TEXT    NOT NULL DEFAULT '[]',

  -- 扫描用：影片所在目录、上次扫描时目录内相关文件的签名（未变化则跳过元数据导入）
  folder_path        TEXT,
  scan_sig           TEXT,

  added_at           INTEGER NOT NULL,
  updated_at         INTEGER NOT NULL,
  metadata_at        INTEGER
);
CREATE INDEX idx_item_list   ON item (library_id, kind, added_at DESC);
CREATE INDEX idx_item_year   ON item (kind, year);
CREATE INDEX idx_item_rating ON item (kind, rating);
CREATE INDEX idx_item_pinyin ON item (kind, pinyin);
CREATE INDEX idx_item_parent ON item (parent_id, season_number, episode_number);
CREATE INDEX idx_item_folder ON item (folder_path);

CREATE TABLE item_title (
  id        INTEGER PRIMARY KEY,
  item_id   INTEGER NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  title     TEXT    NOT NULL,
  language  TEXT,
  region    TEXT,
  kind      TEXT    NOT NULL DEFAULT 'alias' CHECK (kind IN ('alias', 'translated', 'working'))
);
CREATE INDEX idx_item_title ON item_title (item_id);

CREATE TABLE item_rating (
  item_id  INTEGER NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  source   TEXT    NOT NULL,
  value    REAL    NOT NULL,
  votes    INTEGER,
  PRIMARY KEY (item_id, source)
);

CREATE TABLE person (
  id             INTEGER PRIMARY KEY,
  uid            TEXT    NOT NULL UNIQUE,
  name           TEXT    NOT NULL,
  original_name  TEXT,
  sort_name      TEXT,
  pinyin         TEXT,
  gender         TEXT CHECK (gender IN ('male', 'female', 'other')),
  birth_date     TEXT,
  death_date     TEXT,
  birth_place    TEXT,
  biography      TEXT,
  homepage       TEXT,
  photo_id       INTEGER REFERENCES artwork(id) ON DELETE SET NULL,
  locked_fields  TEXT    NOT NULL DEFAULT '[]',
  created_at     INTEGER NOT NULL,
  updated_at     INTEGER NOT NULL
);
CREATE INDEX idx_person_name ON person (name COLLATE NOCASE);

CREATE TABLE person_alias (
  person_id  INTEGER NOT NULL REFERENCES person(id) ON DELETE CASCADE,
  name       TEXT    NOT NULL,
  PRIMARY KEY (person_id, name)
);

CREATE TABLE external_id (
  id         INTEGER PRIMARY KEY,
  item_id    INTEGER REFERENCES item(id)   ON DELETE CASCADE,
  person_id  INTEGER REFERENCES person(id) ON DELETE CASCADE,
  provider   TEXT    NOT NULL,
  value      TEXT    NOT NULL,
  CHECK ((item_id IS NULL) <> (person_id IS NULL))
);
CREATE INDEX idx_extid_item ON external_id (item_id);
CREATE UNIQUE INDEX uq_extid_item   ON external_id (provider, value) WHERE item_id   IS NOT NULL;
CREATE UNIQUE INDEX uq_extid_person ON external_id (provider, value) WHERE person_id IS NOT NULL;

CREATE TABLE media_file (
  id             INTEGER PRIMARY KEY,
  item_id        INTEGER REFERENCES item(id) ON DELETE SET NULL,
  folder_id      INTEGER NOT NULL REFERENCES library_folder(id) ON DELETE CASCADE,
  path           TEXT    NOT NULL UNIQUE,
  rel_path       TEXT    NOT NULL,
  size           INTEGER NOT NULL,
  mtime          INTEGER NOT NULL,
  quick_hash     TEXT,

  edition        TEXT,
  part_number    INTEGER,
  version_label  TEXT,
  is_primary     INTEGER NOT NULL DEFAULT 0,

  container      TEXT,
  duration_ms    INTEGER,
  bitrate        INTEGER,
  video_codec    TEXT,
  width          INTEGER,
  height         INTEGER,
  frame_rate     REAL,
  hdr_format     TEXT,
  probe_state    TEXT NOT NULL DEFAULT 'pending' CHECK (probe_state IN ('pending', 'ok', 'failed', 'skipped')),

  status         TEXT NOT NULL DEFAULT 'online' CHECK (status IN ('online', 'missing', 'ignored')),
  first_seen_at  INTEGER NOT NULL,
  last_seen_at   INTEGER NOT NULL
);
CREATE INDEX idx_file_item   ON media_file (item_id);
CREATE INDEX idx_file_folder ON media_file (folder_id, status);
CREATE INDEX idx_file_hash   ON media_file (quick_hash);

CREATE TABLE media_stream (
  id             INTEGER PRIMARY KEY,
  file_id        INTEGER NOT NULL REFERENCES media_file(id) ON DELETE CASCADE,
  stream_index   INTEGER,
  type           TEXT    NOT NULL CHECK (type IN ('video', 'audio', 'subtitle')),
  codec          TEXT,
  language       TEXT,
  title          TEXT,
  channels       INTEGER,
  is_default     INTEGER NOT NULL DEFAULT 0,
  is_forced      INTEGER NOT NULL DEFAULT 0,
  external_path  TEXT
);
CREATE INDEX idx_stream_file ON media_stream (file_id);

CREATE TABLE collection (
  id          INTEGER PRIMARY KEY,
  uid         TEXT    NOT NULL UNIQUE,
  name        TEXT    NOT NULL,
  sort_name   TEXT,
  overview    TEXT,
  kind        TEXT    NOT NULL DEFAULT 'franchise' CHECK (kind IN ('franchise', 'manual')),
  poster_id   INTEGER REFERENCES artwork(id) ON DELETE SET NULL,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);
CREATE UNIQUE INDEX uq_collection_name ON collection (name, kind);

CREATE TABLE collection_item (
  collection_id  INTEGER NOT NULL REFERENCES collection(id) ON DELETE CASCADE,
  item_id        INTEGER NOT NULL REFERENCES item(id)       ON DELETE CASCADE,
  sort_order     INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (collection_id, item_id)
);
CREATE INDEX idx_coll_item_rev ON collection_item (item_id);

CREATE TABLE artwork (
  id              INTEGER PRIMARY KEY,
  item_id         INTEGER REFERENCES item(id)       ON DELETE CASCADE,
  person_id       INTEGER REFERENCES person(id)     ON DELETE CASCADE,
  collection_id   INTEGER REFERENCES collection(id) ON DELETE CASCADE,
  type            TEXT NOT NULL CHECK (type IN ('poster', 'keyart', 'backdrop', 'still', 'screenshot', 'thumb',
                                                'logo', 'clearart', 'banner', 'disc', 'profile', 'photo')),
  storage         TEXT NOT NULL CHECK (storage IN ('referenced', 'managed', 'remote')),
  path            TEXT,
  remote_url      TEXT,
  source          TEXT NOT NULL,
  content_hash    TEXT,
  source_mtime    INTEGER,
  width           INTEGER,
  height          INTEGER,
  file_size       INTEGER,
  mime            TEXT,
  language        TEXT,
  blurhash        TEXT,
  dominant_color  TEXT,
  frame_time_ms   INTEGER,
  is_primary      INTEGER NOT NULL DEFAULT 0,
  sort_order      INTEGER NOT NULL DEFAULT 0,
  thumbs_ready    INTEGER NOT NULL DEFAULT 0,
  -- 分析失败（文件损坏、0 字节）时记录，避免反复重试
  analyze_error   TEXT,
  created_at      INTEGER NOT NULL,
  CHECK ((item_id IS NOT NULL) + (person_id IS NOT NULL) + (collection_id IS NOT NULL) = 1)
);
CREATE INDEX idx_art_item       ON artwork (item_id, type, sort_order);
CREATE INDEX idx_art_person     ON artwork (person_id, type, sort_order);
CREATE INDEX idx_art_collection ON artwork (collection_id, type, sort_order);
CREATE INDEX idx_art_hash       ON artwork (content_hash);
CREATE INDEX idx_art_pending    ON artwork (thumbs_ready) WHERE thumbs_ready = 0;
CREATE UNIQUE INDEX uq_art_primary_item       ON artwork (item_id, type)       WHERE is_primary = 1 AND item_id IS NOT NULL;
CREATE UNIQUE INDEX uq_art_primary_person     ON artwork (person_id, type)     WHERE is_primary = 1 AND person_id IS NOT NULL;
CREATE UNIQUE INDEX uq_art_primary_collection ON artwork (collection_id, type) WHERE is_primary = 1 AND collection_id IS NOT NULL;

CREATE TABLE credit (
  id          INTEGER PRIMARY KEY,
  item_id     INTEGER NOT NULL REFERENCES item(id)   ON DELETE CASCADE,
  person_id   INTEGER NOT NULL REFERENCES person(id) ON DELETE CASCADE,
  role        TEXT    NOT NULL CHECK (role IN ('actor', 'guest_star', 'director', 'writer', 'producer',
                                               'composer', 'cinematographer', 'editor', 'creator', 'other')),
  character   TEXT,
  job         TEXT,
  is_voice    INTEGER NOT NULL DEFAULT 0,
  sort_order  INTEGER NOT NULL DEFAULT 0,
  UNIQUE (item_id, person_id, role, character)
);
CREATE INDEX idx_credit_person ON credit (person_id, role);
CREATE INDEX idx_credit_item   ON credit (item_id, role, sort_order);

CREATE TABLE genre (
  id    INTEGER PRIMARY KEY,
  slug  TEXT NOT NULL UNIQUE,
  name  TEXT NOT NULL
);
CREATE TABLE item_genre (
  item_id     INTEGER NOT NULL REFERENCES item(id)  ON DELETE CASCADE,
  genre_id    INTEGER NOT NULL REFERENCES genre(id) ON DELETE CASCADE,
  sort_order  INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (item_id, genre_id)
);
CREATE INDEX idx_item_genre_rev ON item_genre (genre_id, item_id);

CREATE TABLE tag (
  id          INTEGER PRIMARY KEY,
  name        TEXT NOT NULL UNIQUE,
  color       TEXT,
  created_at  INTEGER NOT NULL
);
CREATE TABLE item_tag (
  item_id  INTEGER NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  tag_id   INTEGER NOT NULL REFERENCES tag(id)  ON DELETE CASCADE,
  PRIMARY KEY (item_id, tag_id)
);
CREATE INDEX idx_item_tag_rev ON item_tag (tag_id, item_id);

CREATE TABLE studio (
  id        INTEGER PRIMARY KEY,
  name      TEXT NOT NULL UNIQUE,
  logo_url  TEXT
);
CREATE TABLE item_studio (
  item_id    INTEGER NOT NULL REFERENCES item(id)   ON DELETE CASCADE,
  studio_id  INTEGER NOT NULL REFERENCES studio(id) ON DELETE CASCADE,
  PRIMARY KEY (item_id, studio_id)
);

CREATE TABLE item_country (
  item_id  INTEGER NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  country  TEXT    NOT NULL,
  PRIMARY KEY (item_id, country)
);

CREATE TABLE smart_list (
  id          INTEGER PRIMARY KEY,
  name        TEXT    NOT NULL,
  icon        TEXT,
  filter      TEXT    NOT NULL,
  sort        TEXT    NOT NULL,
  sort_order  INTEGER NOT NULL DEFAULT 0,
  created_at  INTEGER NOT NULL
);

CREATE TABLE user_data (
  item_id         INTEGER PRIMARY KEY REFERENCES item(id) ON DELETE CASCADE,
  played          INTEGER NOT NULL DEFAULT 0,
  play_count      INTEGER NOT NULL DEFAULT 0,
  last_played_at  INTEGER,
  position_ms     INTEGER,
  favorite        INTEGER NOT NULL DEFAULT 0,
  user_rating     REAL CHECK (user_rating BETWEEN 0 AND 10),
  note            TEXT,
  updated_at      INTEGER NOT NULL
);
CREATE INDEX idx_ud_recent   ON user_data (last_played_at DESC) WHERE last_played_at IS NOT NULL;
CREATE INDEX idx_ud_favorite ON user_data (favorite) WHERE favorite = 1;

CREATE TABLE play_history (
  id           INTEGER PRIMARY KEY,
  item_id      INTEGER NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  file_id      INTEGER REFERENCES media_file(id) ON DELETE SET NULL,
  player       TEXT,
  started_at   INTEGER NOT NULL,
  ended_at     INTEGER,
  position_ms  INTEGER
);
CREATE INDEX idx_ph_item ON play_history (item_id, started_at DESC);

CREATE TABLE extra (
  id          INTEGER PRIMARY KEY,
  item_id     INTEGER NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  kind        TEXT    NOT NULL CHECK (kind IN ('trailer', 'teaser', 'featurette', 'behind_the_scenes',
                                               'deleted_scene', 'interview', 'other')),
  title       TEXT,
  path        TEXT,
  url         TEXT,
  sort_order  INTEGER NOT NULL DEFAULT 0,
  CHECK (path IS NOT NULL OR url IS NOT NULL)
);
CREATE INDEX idx_extra_item ON extra (item_id);

CREATE TABLE item_attr (
  item_id    INTEGER NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  namespace  TEXT    NOT NULL,
  key        TEXT    NOT NULL,
  value      TEXT    NOT NULL,
  PRIMARY KEY (item_id, namespace, key)
);
CREATE INDEX idx_attr_key ON item_attr (namespace, key);

CREATE TABLE plugin (
  id            TEXT PRIMARY KEY,
  version       TEXT NOT NULL,
  enabled       INTEGER NOT NULL DEFAULT 1,
  granted       TEXT NOT NULL DEFAULT '[]',
  settings      TEXT NOT NULL DEFAULT '{}',
  installed_at  INTEGER NOT NULL
);

CREATE TABLE job (
  id           INTEGER PRIMARY KEY,
  type         TEXT NOT NULL,
  status       TEXT NOT NULL CHECK (status IN ('queued', 'running', 'paused', 'done', 'failed', 'cancelled')),
  payload      TEXT NOT NULL,
  progress     REAL NOT NULL DEFAULT 0,
  error        TEXT,
  created_at   INTEGER NOT NULL,
  started_at   INTEGER,
  finished_at  INTEGER
);

CREATE TABLE change_log (
  id          INTEGER PRIMARY KEY,
  batch_id    TEXT    NOT NULL,
  entity      TEXT    NOT NULL,
  entity_id   INTEGER NOT NULL,
  field       TEXT    NOT NULL,
  old_value   TEXT,
  new_value   TEXT,
  actor       TEXT    NOT NULL,
  created_at  INTEGER NOT NULL
);
CREATE INDEX idx_changelog_batch ON change_log (batch_id);

CREATE TABLE view_state (
  scope  TEXT PRIMARY KEY,
  state  TEXT NOT NULL
);

-- 应用设置（播放器路径等），值为 JSON
CREATE TABLE setting (
  key    TEXT PRIMARY KEY,
  value  TEXT NOT NULL
);

CREATE VIRTUAL TABLE search_index USING fts5(
  entity     UNINDEXED,
  entity_id  UNINDEXED,
  title,
  pinyin,
  people,
  tokenize = 'unicode61 remove_diacritics 2'
);

-- 内置类型：slug 用于多语言与刮削器对齐，name 为中文显示名
INSERT INTO genre (slug, name) VALUES
  ('drama', '剧情'), ('comedy', '喜剧'), ('action', '动作'), ('sci-fi', '科幻'), ('mystery', '悬疑'),
  ('thriller', '惊悚'), ('romance', '爱情'), ('horror', '恐怖'), ('adventure', '冒险'), ('fantasy', '奇幻'),
  ('crime', '犯罪'), ('animation', '动画'), ('documentary', '纪录'), ('war', '战争'), ('history', '历史'),
  ('music', '音乐'), ('family', '家庭'), ('western', '西部'), ('biography', '传记'), ('sport', '运动');
