-- The other assistants that an import reads (ADR-0135).
ALTER TABLE agent_imports DROP CONSTRAINT agent_imports_platform_check;
ALTER TABLE agent_imports ADD CONSTRAINT agent_imports_platform_check CHECK (platform IN (
    'openclaw', 'hermes', 'claude_code', 'chatgpt', 'claude', 'gemini',
    'grok', 'deepseek', 'mistral', 'perplexity', 'openbot', 'nanobot',
    'zeroclaw', 'nullclaw', 'picoclaw', 'nanoclaw', 'open_webui', 'librechat',
    'lobehub', 'anythingllm', 'khoj', 'goose', 'jan', 'chatbox'
));
ALTER TABLE conversations DROP CONSTRAINT conversations_imported_from_check;
ALTER TABLE conversations ADD CONSTRAINT conversations_imported_from_check CHECK (imported_from IN (
    'openclaw', 'hermes', 'claude_code', 'chatgpt', 'claude', 'gemini',
    'grok', 'deepseek', 'mistral', 'perplexity', 'openbot', 'nanobot',
    'zeroclaw', 'nullclaw', 'picoclaw', 'nanoclaw', 'open_webui', 'librechat',
    'lobehub', 'anythingllm', 'khoj', 'goose', 'jan', 'chatbox'
));
ALTER TABLE agent_import_remotes DROP CONSTRAINT agent_import_remotes_folder_check;
ALTER TABLE agent_import_remotes ADD CONSTRAINT agent_import_remotes_folder_check CHECK (folder IN (
    'openclaw', 'hermes', 'claude_code', 'nanobot', 'zeroclaw', 'nullclaw', 'picoclaw', 'path'
));
