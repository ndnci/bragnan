-- The memory tidied every week (ADR-0191): what says the same thing, and what no longer holds, is proposed to its owner.

-- What was put together goes with what it became: forgetting one forgets all of them.
ALTER TABLE memory_items ADD COLUMN merged_into uuid REFERENCES memory_items(id) ON DELETE SET NULL;
CREATE INDEX memory_items_merged_idx ON memory_items (merged_into) WHERE merged_into IS NOT NULL;

CREATE TABLE memory_tidy (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind        text NOT NULL CHECK (kind IN ('merge', 'forget')),
    -- The memories it is about; it goes with any of them (the trigger below).
    items       uuid[] NOT NULL CHECK (cardinality(items) BETWEEN 1 AND 10),
    -- One text for all of them (merge).
    content     text CHECK (char_length(content) BETWEEN 1 AND 2000),
    -- Why: a code of the apps.
    why         text NOT NULL CHECK (why IN ('same', 'past', 'unsure')),
    status      text NOT NULL DEFAULT 'proposed' CHECK (status IN ('proposed', 'done', 'refused')),
    -- Bragnan did it by itself, as the person chose.
    by_itself   boolean NOT NULL DEFAULT false,
    -- What the merge made: it can be taken apart again.
    result_id   uuid REFERENCES memory_items(id) ON DELETE CASCADE,
    created_at  timestamptz NOT NULL DEFAULT now(),
    decided_at  timestamptz,
    CHECK ((kind = 'merge') = (content IS NOT NULL))
);
CREATE INDEX memory_tidy_user_idx ON memory_tidy (user_id, status, created_at DESC);
CREATE INDEX memory_tidy_items_idx ON memory_tidy USING gin (items);

-- Two memories that were looked at together: they are not looked at again until one of them changes.
CREATE TABLE memory_tidy_seen (
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    a           uuid NOT NULL REFERENCES memory_items(id) ON DELETE CASCADE,
    b           uuid NOT NULL REFERENCES memory_items(id) ON DELETE CASCADE,
    PRIMARY KEY (a, b),
    CHECK (a < b)
);
CREATE INDEX memory_tidy_seen_b_idx ON memory_tidy_seen (b);

ALTER TABLE memory_tidy ENABLE ROW LEVEL SECURITY;
CREATE POLICY memory_tidy_own ON memory_tidy FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
ALTER TABLE memory_tidy_seen ENABLE ROW LEVEL SECURITY;
CREATE POLICY memory_tidy_seen_own ON memory_tidy_seen FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON memory_tidy, memory_tidy_seen TO bragnan_app;

-- A text proposed from a memory that is forgotten is forgotten with it.
CREATE FUNCTION memory_tidy_drop() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public, pg_temp AS $$
BEGIN
    DELETE FROM memory_tidy WHERE items @> ARRAY[OLD.id];
    RETURN OLD;
END $$;
CREATE TRIGGER memory_items_drop_tidy AFTER DELETE ON memory_items
    FOR EACH ROW EXECUTE FUNCTION memory_tidy_drop();
