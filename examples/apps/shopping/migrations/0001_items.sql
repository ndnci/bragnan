CREATE TABLE items (
    name        TEXT PRIMARY KEY COLLATE NOCASE,
    quantity    TEXT NOT NULL DEFAULT '',
    done        INTEGER NOT NULL DEFAULT 0,
    added_at    TEXT NOT NULL DEFAULT (datetime('now'))
);
