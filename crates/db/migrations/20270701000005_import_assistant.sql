-- The assistant takes care of an import over SSH (ADR-0181): the key is no longer held to one command, and is kept
-- while a single conversation works on that server, for a day at most as before.
ALTER TABLE agent_import_remotes
    ADD COLUMN mode text NOT NULL DEFAULT 'simple' CHECK (mode IN ('simple', 'assistant')),
    -- What it changes there without asking: nothing, or what is undone as easily.
    ADD COLUMN freedom text NOT NULL DEFAULT 'ask' CHECK (freedom IN ('ask', 'alone')),
    ADD COLUMN conversation_id uuid REFERENCES conversations(id) ON DELETE SET NULL,
    -- Commands run there, those that failed included: there is an end to them.
    ADD COLUMN commands integer NOT NULL DEFAULT 0;

ALTER TABLE agent_import_remotes DROP CONSTRAINT agent_import_remotes_status_check;
ALTER TABLE agent_import_remotes ADD CONSTRAINT agent_import_remotes_status_check
    CHECK (status IN ('waiting', 'working', 'fetched', 'finished', 'failed', 'cancelled', 'expired'));
ALTER TABLE agent_import_remotes DROP CONSTRAINT agent_import_remotes_check;
ALTER TABLE agent_import_remotes ADD CONSTRAINT agent_import_remotes_key_check
    CHECK (status IN ('waiting', 'working') OR ciphertext IS NULL);
ALTER TABLE agent_import_remotes DROP CONSTRAINT agent_import_remotes_folder_check;
ALTER TABLE agent_import_remotes ADD CONSTRAINT agent_import_remotes_folder_check CHECK (folder IN (
    'openclaw', 'hermes', 'claude_code', 'nanobot', 'zeroclaw', 'nullclaw', 'picoclaw', 'path', 'unknown'
));

-- One server at a time for each person, whatever asks.
CREATE UNIQUE INDEX agent_import_remotes_working ON agent_import_remotes (user_id) WHERE status = 'working';
CREATE INDEX agent_import_remotes_conversation ON agent_import_remotes (conversation_id)
    WHERE conversation_id IS NOT NULL;

-- An assistant that Bragnan has never heard of: its files and its documents.
ALTER TABLE agent_imports DROP CONSTRAINT agent_imports_platform_check;
ALTER TABLE agent_imports ADD CONSTRAINT agent_imports_platform_check CHECK (platform IN (
    'openclaw', 'hermes', 'claude_code', 'chatgpt', 'claude', 'gemini',
    'grok', 'deepseek', 'mistral', 'perplexity', 'openbot', 'nanobot',
    'zeroclaw', 'nullclaw', 'picoclaw', 'nanoclaw', 'open_webui', 'librechat',
    'lobehub', 'anythingllm', 'khoj', 'goose', 'jan', 'chatbox', 'other'
));
ALTER TABLE conversations DROP CONSTRAINT conversations_imported_from_check;
ALTER TABLE conversations ADD CONSTRAINT conversations_imported_from_check CHECK (imported_from IN (
    'openclaw', 'hermes', 'claude_code', 'chatgpt', 'claude', 'gemini',
    'grok', 'deepseek', 'mistral', 'perplexity', 'openbot', 'nanobot',
    'zeroclaw', 'nullclaw', 'picoclaw', 'nanoclaw', 'open_webui', 'librechat',
    'lobehub', 'anythingllm', 'khoj', 'goose', 'jan', 'chatbox', 'other'
));

-- The requests of such a conversation.
ALTER TABLE runs DROP CONSTRAINT runs_purpose_check;
ALTER TABLE runs ADD CONSTRAINT runs_purpose_check
    CHECK (purpose IN ('find', 'introduction', 'layout', 'layout_phone', 'moving'));
