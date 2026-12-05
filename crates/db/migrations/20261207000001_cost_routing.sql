-- M-010: prompt cache accounting and light-model routing.

-- Some providers bill writing a prompt prefix to their cache above the normal input price.
-- NULL: billed as normal input.
ALTER TABLE model_prices
    ADD COLUMN cache_write_per_mtok bigint CHECK (cache_write_per_mtok >= 0);

-- Input tokens written to the provider's prompt cache (part of tokens_in).
ALTER TABLE usage_records
    ADD COLUMN cache_write_tokens bigint NOT NULL DEFAULT 0 CHECK (cache_write_tokens >= 0);

-- A profile may name one lighter model for simple, low-risk requests. It never replaces the
-- ordered models: a run escalates to them as soon as it needs more than reading.
ALTER TABLE model_routes ADD COLUMN light boolean NOT NULL DEFAULT false;
ALTER TABLE model_routes ADD CONSTRAINT model_routes_light_single CHECK (NOT light OR position = 0);
DROP INDEX model_routes_user_slot;
DROP INDEX model_routes_ws_slot;
CREATE UNIQUE INDEX model_routes_user_slot ON model_routes (user_id, profile, light, position) WHERE user_id IS NOT NULL;
CREATE UNIQUE INDEX model_routes_ws_slot ON model_routes (workspace_id, profile, light, position) WHERE workspace_id IS NOT NULL;
