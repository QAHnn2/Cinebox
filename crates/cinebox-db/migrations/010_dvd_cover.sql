-- 010：DVD 展开封面（dvdcover）
-- artwork.type 增加 dvdcover；item 增加冗余主图列 dvdcover_id

CREATE TABLE artwork_new (
  id              INTEGER PRIMARY KEY,
  item_id         INTEGER REFERENCES item(id)       ON DELETE CASCADE,
  person_id       INTEGER REFERENCES person(id)     ON DELETE CASCADE,
  collection_id   INTEGER REFERENCES collection(id) ON DELETE CASCADE,
  type            TEXT NOT NULL CHECK (type IN ('poster', 'keyart', 'backdrop', 'still', 'screenshot', 'thumb',
                                                'logo', 'clearart', 'banner', 'disc', 'profile', 'photo', 'dvdcover')),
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
  analyze_error   TEXT,
  created_at      INTEGER NOT NULL,
  hidden          INTEGER NOT NULL DEFAULT 0,
  CHECK ((item_id IS NOT NULL) + (person_id IS NOT NULL) + (collection_id IS NOT NULL) = 1)
);

INSERT INTO artwork_new (
  id, item_id, person_id, collection_id, type, storage, path, remote_url, source, content_hash,
  source_mtime, width, height, file_size, mime, language, blurhash, dominant_color, frame_time_ms,
  is_primary, sort_order, thumbs_ready, analyze_error, created_at, hidden
)
SELECT
  id, item_id, person_id, collection_id, type, storage, path, remote_url, source, content_hash,
  source_mtime, width, height, file_size, mime, language, blurhash, dominant_color, frame_time_ms,
  is_primary, sort_order, thumbs_ready, analyze_error, created_at, hidden
FROM artwork;

DROP TABLE artwork;
ALTER TABLE artwork_new RENAME TO artwork;

CREATE INDEX idx_art_item       ON artwork (item_id, type, sort_order);
CREATE INDEX idx_art_person     ON artwork (person_id, type, sort_order);
CREATE INDEX idx_art_collection ON artwork (collection_id, type, sort_order);
CREATE INDEX idx_art_hash       ON artwork (content_hash);
CREATE INDEX idx_art_pending    ON artwork (thumbs_ready) WHERE thumbs_ready = 0;
CREATE UNIQUE INDEX uq_art_primary_item       ON artwork (item_id, type)       WHERE is_primary = 1 AND item_id IS NOT NULL;
CREATE UNIQUE INDEX uq_art_primary_person     ON artwork (person_id, type)     WHERE is_primary = 1 AND person_id IS NOT NULL;
CREATE UNIQUE INDEX uq_art_primary_collection ON artwork (collection_id, type) WHERE is_primary = 1 AND collection_id IS NOT NULL;

ALTER TABLE item ADD COLUMN dvdcover_id INTEGER REFERENCES artwork(id) ON DELETE SET NULL;