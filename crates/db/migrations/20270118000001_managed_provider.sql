-- A model provider supplied by the host of the instance (ADR-0050): a shared provider written on
-- the system path from the instance's settings, at most one per tenant. People use it like any
-- shared provider; nobody edits or removes it from inside the instance.
ALTER TABLE model_providers ADD COLUMN managed boolean NOT NULL DEFAULT false;
ALTER TABLE model_providers ADD CONSTRAINT model_providers_managed_is_shared
    CHECK (NOT managed OR owner_user_id IS NULL);
-- The host's model for each profile, and its light model: {"economical": "...", "balanced": "...",
-- "performance": "...", "light": "..."}, each key optional. Used for people who chose no models of
-- their own; a profile without a key uses default_model.
ALTER TABLE model_providers ADD COLUMN profile_models jsonb;
ALTER TABLE model_providers ADD CONSTRAINT model_providers_profile_models_managed
    CHECK (profile_models IS NULL OR (managed AND jsonb_typeof(profile_models) = 'object'));
CREATE UNIQUE INDEX model_providers_one_managed ON model_providers (tenant_id) WHERE managed;

-- Request transactions can neither create nor delete it, whatever their role in the instance.
-- Updates stay possible so that another shared provider can become the default.
CREATE POLICY model_providers_managed_insert ON model_providers AS RESTRICTIVE FOR INSERT TO bragnan_app
    WITH CHECK (NOT managed);
CREATE POLICY model_providers_managed_delete ON model_providers AS RESTRICTIVE FOR DELETE TO bragnan_app
    USING (NOT managed);
