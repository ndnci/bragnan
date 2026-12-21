-- Apps that only receive notifications (ADR-0106): ntfy, Gotify, Pushover and a signed webhook.
-- Each person gives their own destination (a topic, a token, a key, an address). It is sealed
-- like every secret (envelope encryption, the link's id in the associated data, rewrapped with the
-- master key: `bragnan_vault::rewrap`); the link's external_id is only `d:` and its id.
ALTER TABLE chat_links
    ADD COLUMN key_version integer,
    ADD COLUMN wrapped_dek bytea,
    ADD COLUMN ciphertext bytea,
    ADD CONSTRAINT chat_links_destination_whole CHECK (
        (ciphertext IS NULL AND wrapped_dek IS NULL AND key_version IS NULL)
        OR (ciphertext IS NOT NULL AND wrapped_dek IS NOT NULL AND key_version IS NOT NULL)
    );

CREATE OR REPLACE FUNCTION instance_option_capability(p_unit text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT CASE
        WHEN p_unit IN ('google', 'microsoft', 'dropbox', 'telegram', 'whatsapp', 'mobile_push',
                        'web_search', 'papers', 'discord', 'slack', 'mattermost', 'rocket_chat',
                        'zulip', 'matrix', 'teams', 'google_chat', 'messenger', 'line', 'viber',
                        'sms', 'signal', 'irc', 'xmpp', 'nextcloud_talk', 'zalo', 'feishu', 'wecom',
                        'dingtalk', 'ntfy', 'gotify', 'pushover', 'webhooks') THEN 'connections'
        WHEN p_unit IN ('model_retries', 'model_failover', 'learning', 'request_limits', 'research') THEN 'models'
        ELSE 'server' END
$$;
