-- Models that run on this server (ADR-0087).

-- ── Being installed ─────────────────────────────────────────────────────────
-- One row per model an administrator asked for, until it is installed. The service that runs the
-- models (LocalAI) downloads one at a time; what it has is asked from it, never copied here.
-- System table: no tenant data, not reachable by the app role.
CREATE TABLE local_model_installs (
    -- Its name in the catalog, or what its address says for one that is not in it.
    name        text PRIMARY KEY CHECK (char_length(name) BETWEEN 1 AND 150),
    -- On Hugging Face, for a model that is not in the catalog.
    address     text CHECK (char_length(address) BETWEEN 1 AND 500),
    state       text NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting', 'downloading', 'failed')),
    -- The service's own reference for the download.
    job         uuid,
    -- Times it was started: the service forgets a download when it restarts.
    tries       smallint NOT NULL DEFAULT 0,
    error       text CHECK (char_length(error) <= 500),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CHECK ((state = 'downloading') = (job IS NOT NULL)),
    CHECK ((state = 'failed') = (error IS NOT NULL))
);
ALTER TABLE local_model_installs ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON local_model_installs FROM bragnan_app;

-- ── Their provider ──────────────────────────────────────────────────────────
-- "This server": shared, one per tenant, written on the system path from what is installed. As for
-- the host's provider, request transactions neither create nor delete it.
ALTER TABLE model_providers ADD CONSTRAINT model_providers_local_models_is_shared
    CHECK (kind <> 'local_models' OR owner_user_id IS NULL);
CREATE UNIQUE INDEX model_providers_one_local_models ON model_providers (tenant_id) WHERE kind = 'local_models';
CREATE POLICY model_providers_local_models_insert ON model_providers AS RESTRICTIVE FOR INSERT TO bragnan_app
    WITH CHECK (kind <> 'local_models');
CREATE POLICY model_providers_local_models_delete ON model_providers AS RESTRICTIVE FOR DELETE TO bragnan_app
    USING (kind <> 'local_models');

-- It answers messages once a model that does is installed: it may only have models that draw.
ALTER TABLE model_providers ALTER COLUMN thinks SET EXPRESSION AS (
    kind NOT IN ('fal','replicate','bfl','stability','elevenlabs','runway','luma','ideogram','recraft')
    AND (kind <> 'local_models' OR default_model IS NOT NULL)
);
