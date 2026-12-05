-- Memory, contexts and retrieval (M-001, ADR-0011).
--
-- Everything here belongs to one user. A memory item or a source can be shared with a workspace
-- (explicit consent): members can then read it, never change it. Embeddings are stored without a
-- fixed dimension (the model may change); an HNSW index covers the default dimension (384) and other
-- dimensions use exact search.

CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- ── Text search configuration per locale ────────────────────────────────────
CREATE FUNCTION memory_ts_config(locale text) RETURNS regconfig LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE split_part(lower(coalesce(locale, '')), '-', 1)
        WHEN 'en' THEN 'english'::regconfig
        WHEN 'fr' THEN 'french'::regconfig
        WHEN 'it' THEN 'italian'::regconfig
        WHEN 'es' THEN 'spanish'::regconfig
        WHEN 'de' THEN 'german'::regconfig
        WHEN 'pt' THEN 'portuguese'::regconfig
        WHEN 'nl' THEN 'dutch'::regconfig
        ELSE 'simple'::regconfig
    END
$$;

-- Language-aware stems plus exact words, so a query in another language still matches names and ids.
CREATE FUNCTION memory_tsv(lang regconfig, title text, body text) RETURNS tsvector LANGUAGE sql IMMUTABLE AS $$
    SELECT setweight(to_tsvector(lang, coalesce(title, '')), 'A')
        || setweight(to_tsvector(lang, coalesce(body, '')), 'B')
        || setweight(to_tsvector('simple'::regconfig, coalesce(title, '') || ' ' || coalesce(body, '')), 'D')
$$;

-- ── Private mode ────────────────────────────────────────────────────────────
-- While on, nothing new is remembered and new messages are deleted after a day.
ALTER TABLE users ADD COLUMN private_mode boolean NOT NULL DEFAULT false;
REVOKE UPDATE ON users FROM bragnan_app;
GRANT UPDATE (display_name, locale, theme, timezone, onboarding_done_at, model_profile, private_mode, updated_at)
    ON users TO bragnan_app;

-- ── Contexts (topics, projects...) ──────────────────────────────────────────
CREATE TYPE context_kind AS ENUM ('topic', 'project', 'person', 'task', 'session');

CREATE TABLE contexts (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id   uuid NOT NULL,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind           context_kind NOT NULL DEFAULT 'topic',
    title          text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 200),
    -- Incremental summary; `summary_stale` when something it covered was forgotten or changed.
    summary        text CHECK (summary IS NULL OR char_length(summary) <= 4000),
    summary_stale  boolean NOT NULL DEFAULT false,
    lang           regconfig NOT NULL DEFAULT 'simple',
    -- Recent words of the context, for lexical routing (bounded, refreshed on each routed message).
    keywords       text NOT NULL DEFAULT '' CHECK (char_length(keywords) <= 8000),
    tsv            tsvector GENERATED ALWAYS AS (memory_tsv(lang, title, coalesce(summary, '') || ' ' || keywords)) STORED,
    merged_into    uuid REFERENCES contexts(id) ON DELETE SET NULL,
    pinned         boolean NOT NULL DEFAULT false,
    archived_at    timestamptz,
    message_count  integer NOT NULL DEFAULT 0,
    last_active_at timestamptz NOT NULL DEFAULT now(),
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX contexts_user_idx ON contexts (user_id, last_active_at DESC) WHERE merged_into IS NULL;
CREATE INDEX contexts_tsv_idx ON contexts USING gin (tsv);

-- Transparent history of routing decisions and of every attach/merge/split.
CREATE TABLE context_events (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    context_id   uuid NOT NULL REFERENCES contexts(id) ON DELETE CASCADE,
    -- created, routed, attached, merged, split, renamed, archived, restored
    kind         text NOT NULL CHECK (kind ~ '^[a-z_]{1,32}$'),
    actor        text NOT NULL CHECK (actor IN ('user', 'agent', 'system')),
    details      jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX context_events_ctx_idx ON context_events (context_id, created_at DESC);

ALTER TABLE conversations ADD COLUMN context_id uuid REFERENCES contexts(id) ON DELETE SET NULL;
ALTER TABLE messages ADD COLUMN context_id uuid REFERENCES contexts(id) ON DELETE SET NULL;
-- Messages written in private mode: excluded from memory and deleted after a day.
ALTER TABLE messages ADD COLUMN ephemeral boolean NOT NULL DEFAULT false;
-- The context a run works in: chosen by the user when they pick a topic, else set by the router.
ALTER TABLE runs ADD COLUMN context_id uuid REFERENCES contexts(id) ON DELETE SET NULL;
CREATE INDEX messages_context_idx ON messages (context_id, created_at) WHERE context_id IS NOT NULL;
CREATE INDEX messages_ephemeral_idx ON messages (created_at) WHERE ephemeral;

-- ── Sources and chunks ──────────────────────────────────────────────────────
CREATE TYPE source_kind AS ENUM ('note', 'document', 'email', 'web', 'message', 'import');
CREATE TYPE source_status AS ENUM ('pending', 'indexed', 'failed');

CREATE TABLE sources (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id   uuid NOT NULL,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    context_id     uuid REFERENCES contexts(id) ON DELETE SET NULL,
    kind           source_kind NOT NULL,
    title          text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 300),
    -- Where it came from (a URL, a file name, a message id). Never a secret.
    origin         text CHECK (origin IS NULL OR char_length(origin) <= 2000),
    mime           text NOT NULL CHECK (char_length(mime) <= 100),
    bytes          bigint NOT NULL CHECK (bytes >= 0),
    -- sha256 of the original bytes: re-ingesting identical content is a no-op.
    content_hash   text NOT NULL CHECK (content_hash ~ '^[0-9a-f]{64}$'),
    version        integer NOT NULL DEFAULT 1,
    -- The previous version of the same origin, kept until the new one is indexed.
    replaces_id    uuid REFERENCES sources(id) ON DELETE SET NULL,
    lang           regconfig NOT NULL DEFAULT 'simple',
    -- The original bytes (the controlled raw archive): downloadable, deleted with the source.
    raw            bytea CHECK (raw IS NULL OR octet_length(raw) <= 26214400),
    -- Extracted plain text; chunk offsets point into it (UTF-8 byte offsets).
    text           text CHECK (text IS NULL OR octet_length(text) <= 8388608),
    metadata       jsonb NOT NULL DEFAULT '{}'::jsonb,
    status         source_status NOT NULL DEFAULT 'pending',
    error          text CHECK (error IS NULL OR char_length(error) <= 500),
    shared         boolean NOT NULL DEFAULT false,
    created_at     timestamptz NOT NULL DEFAULT now(),
    indexed_at     timestamptz,
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX sources_hash_uq ON sources (user_id, content_hash);
CREATE INDEX sources_user_idx ON sources (user_id, created_at DESC);

CREATE TABLE chunks (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id   uuid NOT NULL,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source_id      uuid NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    ordinal        integer NOT NULL,
    start_offset   integer NOT NULL CHECK (start_offset >= 0),
    end_offset     integer NOT NULL CHECK (end_offset > start_offset),
    -- "Title > Section > Subsection"
    heading        text CHECK (heading IS NULL OR char_length(heading) <= 500),
    content        text NOT NULL CHECK (char_length(content) BETWEEN 1 AND 8000),
    content_hash   text NOT NULL,
    tokens         integer NOT NULL,
    lang           regconfig NOT NULL DEFAULT 'simple',
    shared         boolean NOT NULL DEFAULT false,
    tsv            tsvector GENERATED ALWAYS AS (memory_tsv(lang, heading, content)) STORED,
    created_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (source_id, ordinal)
);
CREATE INDEX chunks_tsv_idx ON chunks USING gin (tsv);
CREATE INDEX chunks_user_idx ON chunks (user_id);

-- ── Entities and the graph ──────────────────────────────────────────────────
CREATE TYPE entity_kind AS ENUM ('person', 'project', 'topic', 'organization', 'place', 'document', 'event', 'thing');

CREATE TABLE entities (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id   uuid NOT NULL,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind           entity_kind NOT NULL,
    name           text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    aliases        text[] NOT NULL DEFAULT '{}' CHECK (cardinality(aliases) <= 20),
    description    text CHECK (description IS NULL OR char_length(description) <= 2000),
    context_id     uuid REFERENCES contexts(id) ON DELETE SET NULL,
    -- Entities the agent created on its own are removed with the last memory that mentions them.
    author         text NOT NULL DEFAULT 'user' CHECK (author IN ('user', 'agent', 'document', 'import')),
    shared         boolean NOT NULL DEFAULT false,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX entities_user_idx ON entities (user_id, kind);
CREATE INDEX entities_name_trgm ON entities USING gin (lower(name) gin_trgm_ops);

-- ── Memory items ────────────────────────────────────────────────────────────
CREATE TYPE memory_layer AS ENUM ('profile', 'episodic', 'semantic', 'procedural');
-- confirmed: the user said or approved it; inferred: derived by the agent or a document;
-- hypothesis: unverified, never presented as true.
CREATE TYPE memory_status AS ENUM ('confirmed', 'inferred', 'hypothesis');
CREATE TYPE memory_sensitivity AS ENUM ('normal', 'personal', 'sensitive');

CREATE TABLE memory_items (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id    uuid NOT NULL,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    context_id      uuid REFERENCES contexts(id) ON DELETE SET NULL,
    layer           memory_layer NOT NULL,
    content         text NOT NULL CHECK (char_length(content) BETWEEN 1 AND 2000),
    -- Optional stable key for facts that can change ("home_city"): a new value supersedes the old.
    fact_key        text CHECK (fact_key IS NULL OR fact_key ~ '^[a-z0-9_.:-]{1,100}$'),
    subject_id      uuid REFERENCES entities(id) ON DELETE CASCADE,
    status          memory_status NOT NULL,
    confidence      real NOT NULL DEFAULT 0.7 CHECK (confidence BETWEEN 0 AND 1),
    importance      real NOT NULL DEFAULT 0.5 CHECK (importance BETWEEN 0 AND 1),
    sensitivity     memory_sensitivity NOT NULL DEFAULT 'normal',
    -- Provenance.
    author          text NOT NULL CHECK (author IN ('user', 'agent', 'document', 'import')),
    source_id       uuid REFERENCES sources(id) ON DELETE CASCADE,
    chunk_id        uuid REFERENCES chunks(id) ON DELETE SET NULL,
    message_id      uuid REFERENCES messages(id) ON DELETE SET NULL,
    run_id          uuid,
    -- Validity (when it is true) and observation (when we learned it).
    valid_from      timestamptz,
    valid_to        timestamptz,
    observed_at     timestamptz NOT NULL DEFAULT now(),
    -- Versioning: a correction creates a new version; the old one stays for history.
    version         integer NOT NULL DEFAULT 1,
    previous_id     uuid REFERENCES memory_items(id) ON DELETE SET NULL,
    superseded_at   timestamptz,
    -- Set when this item contradicts another and needs the user's decision.
    conflicts_with  uuid REFERENCES memory_items(id) ON DELETE SET NULL,
    content_hash    text NOT NULL,
    mentions        integer NOT NULL DEFAULT 1,
    last_used_at    timestamptz,
    shared          boolean NOT NULL DEFAULT false,
    lang            regconfig NOT NULL DEFAULT 'simple',
    tsv             tsvector GENERATED ALWAYS AS (memory_tsv(lang, fact_key, content)) STORED,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX memory_items_user_idx ON memory_items (user_id, updated_at DESC) WHERE superseded_at IS NULL;
CREATE INDEX memory_items_tsv_idx ON memory_items USING gin (tsv);
CREATE UNIQUE INDEX memory_items_key_uq ON memory_items (user_id, fact_key)
    WHERE fact_key IS NOT NULL AND superseded_at IS NULL AND conflicts_with IS NULL;
CREATE INDEX memory_items_hash_idx ON memory_items (user_id, content_hash) WHERE superseded_at IS NULL;

-- Entities an item is about or mentions.
CREATE TABLE memory_mentions (
    memory_id   uuid NOT NULL REFERENCES memory_items(id) ON DELETE CASCADE,
    entity_id   uuid NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (memory_id, entity_id)
);
CREATE INDEX memory_mentions_entity_idx ON memory_mentions (entity_id);

CREATE TABLE relations (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    from_id      uuid NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    to_id        uuid NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    -- works_at, sibling_of, part_of, knows, about...
    kind         text NOT NULL CHECK (kind ~ '^[a-z_]{1,40}$'),
    status       memory_status NOT NULL DEFAULT 'inferred',
    confidence   real NOT NULL DEFAULT 0.7 CHECK (confidence BETWEEN 0 AND 1),
    -- The item it was derived from: forgetting the item removes the relation.
    memory_id    uuid REFERENCES memory_items(id) ON DELETE CASCADE,
    source_id    uuid REFERENCES sources(id) ON DELETE CASCADE,
    shared       boolean NOT NULL DEFAULT false,
    created_at   timestamptz NOT NULL DEFAULT now(),
    CHECK (from_id <> to_id),
    UNIQUE (from_id, to_id, kind)
);
CREATE INDEX relations_to_idx ON relations (to_id);

-- ── People (personal CRM, M-009) ────────────────────────────────────────────
CREATE TABLE people (
    entity_id        uuid PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id          uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    first_name       text CHECK (first_name IS NULL OR char_length(first_name) <= 100),
    last_name        text CHECK (last_name IS NULL OR char_length(last_name) <= 100),
    nickname         text CHECK (nickname IS NULL OR char_length(nickname) <= 100),
    relationship     text CHECK (relationship IS NULL OR char_length(relationship) <= 100),
    -- A full date, or only day and month (year unknown): the age is computed, never stored.
    birth_day        smallint CHECK (birth_day BETWEEN 1 AND 31),
    birth_month      smallint CHECK (birth_month BETWEEN 1 AND 12),
    birth_year       smallint CHECK (birth_year BETWEEN 1880 AND 2200),
    -- Per field: 'confirmed' (the user said so) or 'inferred'.
    field_status     jsonb NOT NULL DEFAULT '{}'::jsonb,
    notes            text CHECK (notes IS NULL OR char_length(notes) <= 10000),
    -- Birthday reminders only when the user opts in.
    remind_birthday  boolean NOT NULL DEFAULT false,
    last_contact_at  timestamptz,
    updated_at       timestamptz NOT NULL DEFAULT now(),
    CHECK ((birth_day IS NULL) = (birth_month IS NULL))
);

-- ── Embeddings ──────────────────────────────────────────────────────────────
CREATE TYPE embedding_target AS ENUM ('chunk', 'memory', 'context');

CREATE TABLE embeddings (
    target_kind   embedding_target NOT NULL,
    target_id     uuid NOT NULL,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id  uuid NOT NULL,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- Model id and version, e.g. "fastembed:multilingual-e5-small@1".
    model         text NOT NULL CHECK (char_length(model) <= 200),
    dim           integer NOT NULL CHECK (dim BETWEEN 1 AND 4096),
    content_hash  text NOT NULL,
    embedding     vector NOT NULL CHECK (vector_dims(embedding) = dim),
    shared        boolean NOT NULL DEFAULT false,
    created_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (target_kind, target_id, model),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX embeddings_hash_idx ON embeddings (tenant_id, model, content_hash);
CREATE INDEX embeddings_user_idx ON embeddings (user_id, model);
CREATE INDEX embeddings_hnsw_384 ON embeddings USING hnsw ((embedding::vector(384)) vector_cosine_ops)
    WHERE dim = 384;

-- Targets have no foreign key (three tables): remove embeddings with their target.
CREATE FUNCTION memory_drop_embeddings() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
BEGIN
    DELETE FROM embeddings WHERE target_kind = TG_ARGV[0]::embedding_target AND target_id = OLD.id;
    RETURN OLD;
END $$;
CREATE TRIGGER chunks_drop_embeddings AFTER DELETE ON chunks
    FOR EACH ROW EXECUTE FUNCTION memory_drop_embeddings('chunk');
CREATE TRIGGER memory_items_drop_embeddings AFTER DELETE ON memory_items
    FOR EACH ROW EXECUTE FUNCTION memory_drop_embeddings('memory');
CREATE TRIGGER contexts_drop_embeddings AFTER DELETE ON contexts
    FOR EACH ROW EXECUTE FUNCTION memory_drop_embeddings('context');

-- Which embedding model the instance uses: 'local' (on this machine), 'provider' (a configured
-- model provider; private content only goes to local providers unless an administrator allows it)
-- or 'off' (lexical search only).
ALTER TABLE instance_settings
    ADD COLUMN embedding_mode text NOT NULL DEFAULT 'local' CHECK (embedding_mode IN ('local', 'provider', 'off')),
    ADD COLUMN embedding_provider_id uuid REFERENCES model_providers(id) ON DELETE SET NULL,
    ADD COLUMN embedding_model text CHECK (embedding_model IS NULL OR char_length(embedding_model) <= 200),
    ADD COLUMN embedding_allow_remote boolean NOT NULL DEFAULT false,
    -- The model search uses. Changing models re-embeds in the background; search switches to the
    -- new model only once everything is covered (atomic switch), then the old vectors are removed.
    ADD COLUMN embedding_active text,
    -- Router thresholds calibrated with `bragnan eval calibrate` for the active model (NULL: defaults).
    ADD COLUMN router_calibration jsonb;

-- ── Forgetting ──────────────────────────────────────────────────────────────
-- What the user asked to forget, by content hash only: it is not learned again from the same
-- material unless the user adds it back themselves.
CREATE TABLE memory_tombstones (
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    content_hash  text NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, content_hash)
);

-- ── Row-level security ──────────────────────────────────────────────────────
ALTER TABLE contexts ENABLE ROW LEVEL SECURITY;
ALTER TABLE context_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE sources ENABLE ROW LEVEL SECURITY;
ALTER TABLE chunks ENABLE ROW LEVEL SECURITY;
ALTER TABLE entities ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_mentions ENABLE ROW LEVEL SECURITY;
ALTER TABLE relations ENABLE ROW LEVEL SECURITY;
ALTER TABLE people ENABLE ROW LEVEL SECURITY;
ALTER TABLE embeddings ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_tombstones ENABLE ROW LEVEL SECURITY;

-- Owner: everything. Shared rows: workspace members read only.
CREATE POLICY contexts_owner ON contexts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY context_events_owner ON context_events FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());

CREATE POLICY sources_owner ON sources FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY sources_shared ON sources FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND shared AND workspace_id = ANY (app_workspaces()));

CREATE POLICY chunks_owner ON chunks FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY chunks_shared_read ON chunks FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND shared AND workspace_id = ANY (app_workspaces()));

CREATE POLICY entities_owner ON entities FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY entities_shared ON entities FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND shared AND workspace_id = ANY (app_workspaces()));

CREATE POLICY memory_items_owner ON memory_items FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY memory_items_shared ON memory_items FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND shared AND superseded_at IS NULL AND workspace_id = ANY (app_workspaces()));

CREATE POLICY memory_mentions_owner ON memory_mentions FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());

-- A shared relation is visible only when both ends are visible too (no leak through edges).
CREATE POLICY relations_owner ON relations FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY relations_shared ON relations FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND shared
           AND EXISTS (SELECT 1 FROM entities e WHERE e.id = from_id)
           AND EXISTS (SELECT 1 FROM entities e WHERE e.id = to_id));

CREATE POLICY people_owner ON people FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());

CREATE POLICY embeddings_owner ON embeddings FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY embeddings_shared ON embeddings FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND shared AND workspace_id = ANY (app_workspaces()));

CREATE POLICY memory_tombstones_owner ON memory_tombstones FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());

GRANT SELECT, INSERT, UPDATE, DELETE ON contexts, context_events, sources, chunks, entities, memory_items,
    memory_mentions, relations, people, embeddings, memory_tombstones TO bragnan_app;
