ALTER TABLE person ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;
ALTER TABLE collection ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;

CREATE INDEX idx_person_favorite ON person (favorite) WHERE favorite = 1;
CREATE INDEX idx_collection_favorite ON collection (favorite) WHERE favorite = 1;