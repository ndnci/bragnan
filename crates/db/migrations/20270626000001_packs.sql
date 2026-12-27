-- Packs (ADR-0211): skills, automations, connections and instructions that go together, added at once and taken away at
-- once. Only what a person added is kept here: the packs that come with Bragnan are part of the program.
CREATE TABLE packs (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    slug         text NOT NULL CHECK (char_length(slug) BETWEEN 1 AND 64),
    -- `bragnan`: it came with the program. `file`: somebody gave it to them.
    source       text NOT NULL CHECK (source IN ('bragnan', 'file')),
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
    version      text NOT NULL CHECK (char_length(version) BETWEEN 1 AND 40),
    -- The whole file, for one that came in a file: what was left out can still be added.
    content      jsonb CHECK ((content IS NOT NULL) = (source = 'file')),
    installed_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, user_id, source, slug)
);

-- What each one brought, to take it away again.
CREATE TABLE pack_items (
    pack_id   uuid NOT NULL,
    tenant_id uuid NOT NULL,
    user_id   uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- Where it is in the pack: `automations/week-plan`, `instructions/0`.
    key       text NOT NULL CHECK (char_length(key) BETWEEN 1 AND 120),
    kind      text NOT NULL CHECK (kind IN ('skill', 'automation', 'connection', 'instruction')),
    target_id uuid NOT NULL,
    -- What it was when it was added: what the person changed since is theirs, and stays.
    mark      text NOT NULL CHECK (char_length(mark) <= 100),
    PRIMARY KEY (pack_id, key),
    FOREIGN KEY (tenant_id, pack_id) REFERENCES packs(tenant_id, id) ON DELETE CASCADE
);

ALTER TABLE packs ENABLE ROW LEVEL SECURITY;
CREATE POLICY packs_own ON packs FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON packs TO bragnan_app;
ALTER TABLE pack_items ENABLE ROW LEVEL SECURITY;
CREATE POLICY pack_items_own ON pack_items FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON pack_items TO bragnan_app;
