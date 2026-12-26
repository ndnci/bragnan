-- Groups and topics of the chat apps (ADR-0186): a topic, or a group without topics, is a conversation of its own.

-- Who a person is in the app. In most apps a private chat has an id of its own, and a message written in a group
-- only names its writer: learned from what the person writes in private.
ALTER TABLE chat_links ADD COLUMN sender_id text CHECK (length(sender_id) BETWEEN 1 AND 500);
CREATE INDEX chat_links_sender_idx ON chat_links (channel, sender_id) WHERE sender_id IS NOT NULL;
-- Telegram gives a private chat the id of its person: who linked theirs before is known in a group at once.
UPDATE chat_links SET sender_id = external_id WHERE channel = 'telegram';

-- A group where the assistant answers. `user_id` is the person who connected it, whoever writes there.
CREATE TABLE chat_groups (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    link_id       uuid NOT NULL REFERENCES chat_links(id) ON DELETE CASCADE,
    channel       text NOT NULL CHECK (channel ~ '^[a-z][a-z_]{1,29}$'),
    external_id   text NOT NULL CHECK (length(external_id) BETWEEN 1 AND 500),
    title         text NOT NULL DEFAULT '' CHECK (length(title) <= 200),
    -- Everything the person writes there is for the assistant; otherwise only what mentions it.
    every_message boolean NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (channel, external_id)
);
CREATE INDEX chat_groups_link_idx ON chat_groups (link_id);

ALTER TABLE chat_groups ENABLE ROW LEVEL SECURITY;
CREATE POLICY chat_groups_own ON chat_groups FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON chat_groups TO bragnan_app;

-- Where a conversation goes on: a topic of the private chat, a group, or a topic of a group.
CREATE TABLE chat_places (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    link_id      uuid NOT NULL REFERENCES chat_links(id) ON DELETE CASCADE,
    group_id     uuid REFERENCES chat_groups(id) ON DELETE CASCADE,
    topic        text CHECK (length(topic) BETWEEN 1 AND 200),
    title        text NOT NULL DEFAULT '' CHECK (length(title) <= 200),
    -- The subject of the memory everything written there is filed under, when the person chose one.
    context_id   uuid REFERENCES contexts(id) ON DELETE SET NULL,
    fresh_from   timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz NOT NULL DEFAULT now(),
    CHECK (group_id IS NOT NULL OR topic IS NOT NULL),
    UNIQUE NULLS NOT DISTINCT (link_id, group_id, topic)
);
CREATE INDEX chat_places_group_idx ON chat_places (group_id);

ALTER TABLE chat_places ENABLE ROW LEVEL SECURITY;
CREATE POLICY chat_places_own ON chat_places FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON chat_places TO bragnan_app;

-- An answer goes back where it was asked, or to the private chat once that place is gone. Without a reference: what
-- was asked in a group that is gone never becomes the conversation of the private chat.
ALTER TABLE chat_runs ADD COLUMN place_id uuid;
CREATE INDEX chat_runs_place_idx ON chat_runs (link_id, place_id);
ALTER TABLE chat_received ADD COLUMN place_id uuid REFERENCES chat_places(id) ON DELETE SET NULL;

-- One question waits for its number in each place, not in each chat.
ALTER TABLE chat_choices ADD COLUMN place_id uuid REFERENCES chat_places(id) ON DELETE CASCADE;
ALTER TABLE chat_choices DROP CONSTRAINT chat_choices_pkey;
ALTER TABLE chat_choices ADD CONSTRAINT chat_choices_place_key UNIQUE NULLS NOT DISTINCT (link_id, place_id);
