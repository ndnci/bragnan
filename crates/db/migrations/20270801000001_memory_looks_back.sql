-- The conversations of the day read again at night (ADR-0256): what their owner said of themselves and was not kept at the
-- time is kept, or proposed, with the words it was read in.

-- Up to where a person's conversations were read again, and when their memory was last tidied.
CREATE TABLE memory_nights (
    user_id     uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    -- Messages written before this were read again, or are too old to be.
    read_until  timestamptz NOT NULL DEFAULT now(),
    looked_at   timestamptz NOT NULL DEFAULT now(),
    tidied_at   timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE memory_finds (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- Its words are quoted here: they go with it.
    message_id   uuid NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    quote        text NOT NULL CHECK (char_length(quote) BETWEEN 1 AND 500),
    layer        memory_layer NOT NULL,
    content      text NOT NULL CHECK (char_length(content) BETWEEN 1 AND 2000),
    fact_key     text CHECK (char_length(fact_key) BETWEEN 1 AND 100),
    sensitivity  memory_sensitivity NOT NULL DEFAULT 'normal',
    status       text NOT NULL CHECK (status IN ('proposed', 'kept', 'refused')),
    -- Bragnan kept it by itself, as the person chose.
    by_itself    boolean NOT NULL DEFAULT false,
    memory_id    uuid REFERENCES memory_items(id) ON DELETE CASCADE,
    created_at   timestamptz NOT NULL DEFAULT now(),
    decided_at   timestamptz,
    CHECK ((status = 'kept') = (memory_id IS NOT NULL))
);
CREATE INDEX memory_finds_user_idx ON memory_finds (user_id, status, created_at DESC);
CREATE INDEX memory_finds_message_idx ON memory_finds (message_id);
CREATE INDEX memory_finds_memory_idx ON memory_finds (memory_id) WHERE memory_id IS NOT NULL;

ALTER TABLE memory_nights ENABLE ROW LEVEL SECURITY;
CREATE POLICY memory_nights_own ON memory_nights FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
ALTER TABLE memory_finds ENABLE ROW LEVEL SECURITY;
CREATE POLICY memory_finds_own ON memory_finds FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON memory_nights, memory_finds TO bragnan_app;

-- What the memory spends by itself is counted apart: it has a limit of its own.
DO $$
DECLARE known text;
BEGIN
    SELECT string_agg(quote_literal(m[1]), ', ') INTO known
      FROM pg_constraint c, regexp_matches(pg_get_constraintdef(c.oid), '''([a-z_]+)''', 'g') AS m
     WHERE c.conrelid = 'runs'::regclass AND c.conname = 'runs_trigger_check';
    ALTER TABLE runs DROP CONSTRAINT runs_trigger_check;
    EXECUTE format('ALTER TABLE runs ADD CONSTRAINT runs_trigger_check CHECK (trigger IN (%s, ''memory''))', known);
END $$;

-- `bragnan_settings::Unit::capability` says the same.
CREATE OR REPLACE FUNCTION instance_option_capability(p_unit text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT CASE
        WHEN p_unit IN ('google', 'microsoft', 'dropbox', 'telegram', 'whatsapp', 'mobile_push',
                        'web_search', 'papers', 'discord', 'slack', 'mattermost', 'rocket_chat',
                        'zulip', 'matrix', 'teams', 'google_chat', 'messenger', 'line', 'viber',
                        'sms', 'signal', 'irc', 'xmpp', 'nextcloud_talk', 'zalo', 'feishu', 'wecom',
                        'dingtalk', 'ntfy', 'gotify', 'pushover', 'webhooks', 'together',
                        'tuning_localai', 'traces') THEN 'connections'
        WHEN p_unit IN ('model_retries', 'model_failover', 'learning', 'request_limits', 'research',
                        'topics', 'private_hours', 'private_listed', 'wake_phrase', 'thinking',
                        'go_on_alone', 'compaction', 'memory_by_itself') THEN 'models'
        WHEN p_unit = 'home_layout' OR p_unit LIKE 'feature\_%' THEN 'features'
        ELSE 'server' END
$$;

-- What the memory asked a model is not kept twice: once its answer was used, only the memories hold what it said, and
-- forgetting one of them leaves nothing behind. The request stays, with what it cost.
CREATE FUNCTION memory_night_forget(p_run uuid) RETURNS void LANGUAGE sql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
    WITH mine AS (SELECT id FROM runs WHERE id = p_run AND trigger = 'memory' AND tenant_id = app_tenant() AND user_id = app_user()),
         events AS (DELETE FROM run_events WHERE run_id IN (SELECT id FROM mine) AND type = 'message.created'),
         turns AS (DELETE FROM run_turns WHERE run_id IN (SELECT id FROM mine))
    DELETE FROM messages WHERE run_id IN (SELECT id FROM mine)
$$;
REVOKE ALL ON FUNCTION memory_night_forget(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION memory_night_forget(uuid) TO bragnan_app;
