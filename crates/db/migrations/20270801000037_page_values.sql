-- Data that the widgets of pages share (ADR-0285): a number of people, a date, a place. One is changed in one place, and every
-- widget that uses it follows. Each belongs to one person, and is on all their pages unless they chose some.

CREATE TABLE page_values (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- What texts and formulas call it: made from its first name, and it never changes.
    name        text NOT NULL CHECK (name ~ '^[a-z][a-z0-9_]{0,59}$'),
    label       text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 80),
    kind        text NOT NULL CHECK (kind IN ('number', 'text', 'date', 'choice', 'switch', 'place', 'places')),
    -- What was typed; nothing when it is worked out.
    value       jsonb CHECK (value IS NULL OR octet_length(value::text) <= 60000),
    -- Its unit, its limits, its choices.
    shape       jsonb NOT NULL DEFAULT '{}'::jsonb
                CHECK (jsonb_typeof(shape) = 'object' AND octet_length(shape::text) <= 10000),
    -- Where it comes from, when it is worked out: a formula or a table.
    source      jsonb CHECK (source IS NULL OR (jsonb_typeof(source) = 'object' AND octet_length(source::text) <= 4000)),
    everywhere  boolean NOT NULL DEFAULT true,
    position    double precision NOT NULL DEFAULT 0,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (source IS NULL OR value IS NULL),
    UNIQUE (user_id, name),
    UNIQUE (tenant_id, user_id, id)
);

-- The pages where it is, when it is not on all of them.
CREATE TABLE page_value_pages (
    value_id   uuid NOT NULL,
    page_id    uuid NOT NULL,
    tenant_id  uuid NOT NULL,
    user_id    uuid NOT NULL,
    PRIMARY KEY (value_id, page_id),
    FOREIGN KEY (tenant_id, user_id, value_id) REFERENCES page_values(tenant_id, user_id, id) ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, user_id, page_id) REFERENCES pages(tenant_id, user_id, id) ON DELETE CASCADE
);
CREATE INDEX page_value_pages_page_idx ON page_value_pages (page_id);

-- What a widget uses, written when it is saved. Whoever sees the page sees these, and nothing else of its owner's data.
CREATE TABLE page_tile_values (
    tile_id    uuid NOT NULL REFERENCES page_tiles(id) ON DELETE CASCADE,
    value_id   uuid NOT NULL REFERENCES page_values(id) ON DELETE CASCADE,
    page_id    uuid NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    tenant_id  uuid NOT NULL,
    -- The widget names it; otherwise a formula that the widget names needs it.
    direct     boolean NOT NULL DEFAULT true,
    PRIMARY KEY (tile_id, value_id)
);
CREATE INDEX page_tile_values_value_idx ON page_tile_values (value_id);
CREATE INDEX page_tile_values_page_idx ON page_tile_values (page_id);

-- What the caller may do with one: own, change (its value alone), see, or NULL.
CREATE FUNCTION app_value_access(p_value uuid) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT CASE
        WHEN v.user_id = app_user() THEN 'own'
        ELSE (
            SELECT CASE WHEN bool_or(a.access = 'change') THEN 'change' WHEN count(a.access) > 0 THEN 'see' END
            FROM (
                SELECT app_page_access(on_page.page_id) AS access
                FROM (SELECT u.page_id FROM page_tile_values u WHERE u.value_id = v.id
                      UNION SELECT w.page_id FROM page_value_pages w WHERE w.value_id = v.id) on_page
            ) a
        )
    END
    FROM page_values v WHERE v.id = p_value AND v.tenant_id = app_tenant()
$$;
REVOKE ALL ON FUNCTION app_value_access(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_value_access(uuid) TO bragnan_app;

ALTER TABLE page_values ENABLE ROW LEVEL SECURITY;
CREATE POLICY page_values_read ON page_values FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_value_access(id) IS NOT NULL));
CREATE POLICY page_values_insert ON page_values FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY page_values_update ON page_values FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_value_access(id) = 'change'))
    WITH CHECK (tenant_id = app_tenant());
CREATE POLICY page_values_delete ON page_values FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, DELETE ON page_values TO bragnan_app;
-- Neither its owner nor its name ever changes.
GRANT UPDATE (label, value, shape, source, everywhere, position, updated_at) ON page_values TO bragnan_app;

-- Somebody who may change a page changes what its data are worth, never what they are.
CREATE FUNCTION page_values_only_worth() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF current_user = 'bragnan_app' AND OLD.user_id <> app_user()
       AND (NEW.label, NEW.shape, NEW.source, NEW.everywhere, NEW.position)
           IS DISTINCT FROM (OLD.label, OLD.shape, OLD.source, OLD.everywhere, OLD.position) THEN
        RAISE EXCEPTION 'only the value of data that belongs to somebody else changes' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER page_values_only_worth BEFORE UPDATE ON page_values FOR EACH ROW EXECUTE FUNCTION page_values_only_worth();

ALTER TABLE page_value_pages ENABLE ROW LEVEL SECURITY;
CREATE POLICY page_value_pages_read ON page_value_pages FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_page_access(page_id) IS NOT NULL));
CREATE POLICY page_value_pages_insert ON page_value_pages FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY page_value_pages_delete ON page_value_pages FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, DELETE ON page_value_pages TO bragnan_app;

ALTER TABLE page_tile_values ENABLE ROW LEVEL SECURITY;
CREATE POLICY page_tile_values_read ON page_tile_values FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND app_page_access(page_id) IS NOT NULL);
-- Who changes a page uses in it what they see: their own data, on their own pages, or what the page has already.
CREATE POLICY page_tile_values_insert ON page_tile_values FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND app_page_access(page_id) IN ('own', 'change')
        AND EXISTS (SELECT 1 FROM page_tiles t WHERE t.id = tile_id AND t.page_id = page_tile_values.page_id)
        AND EXISTS (SELECT 1 FROM page_values v JOIN pages p ON p.user_id = v.user_id
                    WHERE v.id = value_id AND p.id = page_tile_values.page_id));
CREATE POLICY page_tile_values_delete ON page_tile_values FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND app_page_access(page_id) IN ('own', 'change'));
GRANT SELECT, INSERT, DELETE ON page_tile_values TO bragnan_app;

-- Told as it changes (ADR-0189) to its owner, and to everyone who sees a page that uses it.
CREATE FUNCTION tell_of_value() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    r record;
    s record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    PERFORM pg_notify('bragnan_changes', 'values:p:' || r.user_id);
    FOR s IN SELECT DISTINCT sh.user_id, sh.workspace_id FROM page_shares sh
             WHERE sh.page_id IN (SELECT u.page_id FROM page_tile_values u WHERE u.value_id = r.id
                                  UNION SELECT w.page_id FROM page_value_pages w WHERE w.value_id = r.id) LOOP
        IF s.user_id IS NOT NULL THEN
            PERFORM pg_notify('bragnan_changes', 'values:p:' || s.user_id);
        ELSE
            PERFORM pg_notify('bragnan_changes', 'values:s:' || s.workspace_id);
        END IF;
    END LOOP;
    RETURN NULL;
END $$;
CREATE TRIGGER page_values_tell AFTER INSERT OR UPDATE OR DELETE ON page_values FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_value();
