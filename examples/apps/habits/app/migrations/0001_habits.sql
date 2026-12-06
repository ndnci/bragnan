CREATE TABLE habits (
    name        TEXT PRIMARY KEY COLLATE NOCASE,
    created_at  TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE checkins (
    habit  TEXT NOT NULL REFERENCES habits(name) ON DELETE CASCADE,
    day    TEXT NOT NULL,
    PRIMARY KEY (habit, day)
);
