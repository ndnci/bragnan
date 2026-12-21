-- The chat apps of ADR-0103 are connections too (ADR-0096; `Unit::capability` says the same in
-- Rust).
CREATE OR REPLACE FUNCTION instance_option_capability(p_unit text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT CASE
        WHEN p_unit IN ('google', 'microsoft', 'dropbox', 'telegram', 'whatsapp', 'mobile_push',
                        'web_search', 'papers', 'discord', 'slack', 'mattermost', 'rocket_chat',
                        'zulip', 'matrix', 'teams', 'google_chat', 'messenger', 'line', 'viber',
                        'sms') THEN 'connections'
        WHEN p_unit IN ('model_retries', 'model_failover', 'learning', 'request_limits', 'research') THEN 'models'
        ELSE 'server' END
$$;

-- A Microsoft Teams conversation id is longer than the ids of other chat apps.
ALTER TABLE chat_links DROP CONSTRAINT chat_links_external_id_check;
ALTER TABLE chat_links ADD CONSTRAINT chat_links_external_id_check
    CHECK (length(external_id) BETWEEN 1 AND 500);
