-- These entries outlive their wardrobe rows so interrupted filesystem work can resume.
CREATE TABLE media_publications (
    media_id TEXT PRIMARY KEY NOT NULL,
    item_id TEXT NOT NULL,
    final_path TEXT NOT NULL UNIQUE,
    stage_path TEXT NOT NULL UNIQUE
);

CREATE TABLE media_deletions (
    relative_path TEXT PRIMARY KEY NOT NULL,
    item_id TEXT NOT NULL,
    file_identity TEXT
);

-- Historic media records may share a path. Keep all of them and index the final-reference check.
CREATE INDEX item_media_relative_file_path ON item_media(relative_file_path COLLATE NOCASE);
