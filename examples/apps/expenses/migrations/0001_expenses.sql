CREATE TABLE expenses (
    id          INTEGER PRIMARY KEY,
    spent_on    TEXT NOT NULL,
    amount      TEXT NOT NULL,
    category    TEXT NOT NULL COLLATE NOCASE,
    note        TEXT NOT NULL DEFAULT ''
);
CREATE INDEX expenses_by_day ON expenses (spent_on);
