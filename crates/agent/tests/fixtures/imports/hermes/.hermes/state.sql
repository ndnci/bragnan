-- Built into state.db by the tests (Hermes Agent's SQLite session store, abridged).
CREATE TABLE schema_version (version INTEGER NOT NULL);
INSERT INTO schema_version VALUES (6);
CREATE TABLE sessions (
    id TEXT PRIMARY KEY, source TEXT NOT NULL, user_id TEXT, model TEXT, system_prompt TEXT,
    parent_session_id TEXT, started_at REAL NOT NULL, ended_at REAL, end_reason TEXT,
    message_count INTEGER DEFAULT 0, input_tokens INTEGER DEFAULT 0, output_tokens INTEGER DEFAULT 0, title TEXT
);
CREATE TABLE messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL REFERENCES sessions(id), role TEXT NOT NULL,
    content TEXT, tool_call_id TEXT, tool_calls TEXT, tool_name TEXT, timestamp REAL NOT NULL,
    token_count INTEGER, finish_reason TEXT
);
INSERT INTO sessions (id, source, model, started_at, ended_at, message_count, title)
VALUES ('20261102_100000_a1b2', 'cli', 'openai/gpt-5', 1793613600.0, 1793613900.0, 4, 'Atlas release checklist'),
       ('20261103_080000_c3d4', 'telegram', 'openai/gpt-5', 1793692800.0, NULL, 2, NULL);
INSERT INTO messages (session_id, role, content, timestamp) VALUES
    ('20261102_100000_a1b2', 'system', 'You are Hermes.', 1793613600.0),
    ('20261102_100000_a1b2', 'user', 'What is left before the Atlas release?', 1793613601.0),
    ('20261102_100000_a1b2', 'assistant', 'Two things: the changelog and the migration test.', 1793613605.0),
    ('20261102_100000_a1b2', 'tool', '{"results": []}', 1793613606.0),
    ('20261103_080000_c3d4', 'user', 'Good morning, what is on today?', 1793692800.0),
    ('20261103_080000_c3d4', 'assistant', 'Stand-up at 9:30 and the dentist at 14:00.', 1793692803.0);
