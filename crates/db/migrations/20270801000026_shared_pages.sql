-- Pages shown to others (ADR-0270): to people and to shared spaces of this instance, with what they may do, and on the web, to
-- anyone who has the address.

CREATE TABLE page_shares (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    page_id      uuid NOT NULL,
    tenant_id    uuid NOT NULL,
    -- Whose page it is.
    owner_id     uuid NOT NULL,
    -- One person, or everybody in a space.
    user_id      uuid REFERENCES users(id) ON DELETE CASCADE,
    workspace_id uuid REFERENCES workspaces(id) ON DELETE CASCADE,
    -- They may add, change and move what it holds; otherwise they only see it.
    can_change   boolean NOT NULL DEFAULT false,
    created_at   timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(user_id, workspace_id) = 1),
    CHECK (user_id IS DISTINCT FROM owner_id),
    UNIQUE (page_id, user_id),
    UNIQUE (page_id, workspace_id),
    FOREIGN KEY (tenant_id, owner_id, page_id) REFERENCES pages(tenant_id, user_id, id) ON DELETE CASCADE
);
CREATE INDEX page_shares_user_idx ON page_shares (user_id) WHERE user_id IS NOT NULL;
CREATE INDEX page_shares_workspace_idx ON page_shares (workspace_id) WHERE workspace_id IS NOT NULL;

-- What the caller may do with a page: own, change, see, or NULL. Reads the shares without their row-level security, for the
-- policies of the pages.
CREATE FUNCTION app_page_access(p_page uuid) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT CASE
        WHEN p.user_id = app_user() THEN 'own'
        WHEN bool_or(s.can_change) THEN 'change'
        WHEN count(s.id) > 0 THEN 'see'
    END
    FROM pages p
    LEFT JOIN page_shares s ON s.page_id = p.id
                           AND (s.user_id = app_user() OR s.workspace_id = ANY (app_workspaces()))
    WHERE p.id = p_page AND p.tenant_id = app_tenant()
    GROUP BY p.user_id
$$;
REVOKE ALL ON FUNCTION app_page_access(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_page_access(uuid) TO bragnan_app;

DROP POLICY pages_own ON pages;
CREATE POLICY pages_read ON pages FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_page_access(id) IS NOT NULL));
CREATE POLICY pages_insert ON pages FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY pages_update ON pages FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND app_page_access(id) IN ('own', 'change'))
    WITH CHECK (tenant_id = app_tenant());
CREATE POLICY pages_delete ON pages FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());
-- Nobody gives a page to somebody else, nor takes one.
REVOKE UPDATE ON pages FROM bragnan_app;
GRANT UPDATE (name, icon, colour, position, updated_at) ON pages TO bragnan_app;

DROP POLICY page_tiles_own ON page_tiles;
CREATE POLICY page_tiles_read ON page_tiles FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_page_access(page_id) IS NOT NULL));
CREATE POLICY page_tiles_insert ON page_tiles FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND app_page_access(page_id) IN ('own', 'change'));
CREATE POLICY page_tiles_update ON page_tiles FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND app_page_access(page_id) IN ('own', 'change'))
    WITH CHECK (tenant_id = app_tenant());
CREATE POLICY page_tiles_delete ON page_tiles FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND app_page_access(page_id) IN ('own', 'change'));
REVOKE UPDATE ON page_tiles FROM bragnan_app;
GRANT UPDATE (title, colour, config, x, y, w, h, updated_at) ON page_tiles TO bragnan_app;

ALTER TABLE page_shares ENABLE ROW LEVEL SECURITY;
-- Who shares a page, and those it is shared with. Only its owner changes who that is, among the people of their shared spaces.
CREATE POLICY page_shares_read ON page_shares FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant()
           AND (owner_id = app_user() OR user_id = app_user() OR workspace_id = ANY (app_workspaces())));
CREATE POLICY page_shares_insert ON page_shares FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND owner_id = app_user()
        AND (workspace_id IS NULL OR (workspace_id = ANY (app_workspaces())
             AND EXISTS (SELECT 1 FROM workspaces w WHERE w.id = workspace_id AND w.kind <> 'personal')))
        AND (user_id IS NULL OR EXISTS (SELECT 1 FROM memberships m
             WHERE m.user_id = page_shares.user_id AND m.workspace_id = ANY (app_workspaces()))));
CREATE POLICY page_shares_update ON page_shares FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND owner_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND owner_id = app_user());
-- Somebody a page was shared with leaves it by themselves.
CREATE POLICY page_shares_delete ON page_shares FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND (owner_id = app_user() OR user_id = app_user()));
GRANT SELECT, INSERT, DELETE ON page_shares TO bragnan_app;
GRANT UPDATE (can_change) ON page_shares TO bragnan_app;

-- A page on the web. What it shows is a copy, made when its owner puts it there; the copy follows the page when they chose that.
CREATE TABLE public_pages (
    page_id       uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL,
    user_id       uuid NOT NULL,
    slug          text NOT NULL UNIQUE CHECK (slug ~ '^[a-z0-9-]{10,64}$'),
    locale        text NOT NULL,
    -- { "name", "icon", "colour", "tiles": [...] }
    shown         jsonb NOT NULL CHECK (jsonb_typeof(shown) = 'object'),
    -- What `shown` was made from.
    copied_at     timestamptz NOT NULL DEFAULT now(),
    follows       boolean NOT NULL DEFAULT false,
    password_hash text,
    -- Without it, until its owner takes it off.
    expires_at    timestamptz,
    -- Search engines may list it.
    listed        boolean NOT NULL DEFAULT false,
    opened        bigint NOT NULL DEFAULT 0,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    CHECK (NOT listed OR password_hash IS NULL),
    FOREIGN KEY (tenant_id, user_id, page_id) REFERENCES pages(tenant_id, user_id, id) ON DELETE CASCADE
);
CREATE INDEX public_pages_user_idx ON public_pages (user_id);
ALTER TABLE public_pages ENABLE ROW LEVEL SECURITY;
CREATE POLICY public_pages_own ON public_pages FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON public_pages TO bragnan_app;

-- Told as they change to everyone who sees the page, and not only to its owner.
CREATE FUNCTION tell_of_page() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    r record;
    v_page uuid;
    s record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    IF TG_TABLE_NAME = 'pages' THEN v_page := r.id; ELSE v_page := r.page_id; END IF;
    PERFORM pg_notify('bragnan_changes', 'pages:p:' || r.user_id);
    FOR s IN SELECT user_id, workspace_id FROM page_shares WHERE page_id = v_page LOOP
        IF s.user_id IS NOT NULL THEN
            PERFORM pg_notify('bragnan_changes', 'pages:p:' || s.user_id);
        ELSE
            PERFORM pg_notify('bragnan_changes', 'pages:s:' || s.workspace_id);
        END IF;
    END LOOP;
    RETURN NULL;
END $$;
CREATE FUNCTION tell_of_page_share() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    r record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    PERFORM pg_notify('bragnan_changes', 'pages:p:' || r.owner_id);
    IF r.user_id IS NOT NULL THEN
        PERFORM pg_notify('bragnan_changes', 'pages:p:' || r.user_id);
    ELSE
        PERFORM pg_notify('bragnan_changes', 'pages:s:' || r.workspace_id);
    END IF;
    RETURN NULL;
END $$;
DROP TRIGGER pages_tell ON pages;
DROP TRIGGER page_tiles_tell ON page_tiles;
CREATE TRIGGER pages_tell AFTER INSERT OR UPDATE OR DELETE ON pages FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_page();
CREATE TRIGGER page_tiles_tell AFTER INSERT OR UPDATE OR DELETE ON page_tiles FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_page();
CREATE TRIGGER page_shares_tell AFTER INSERT OR UPDATE OR DELETE ON page_shares FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_page_share();
-- An opening is not a change.
CREATE TRIGGER public_pages_tell AFTER INSERT OR UPDATE OF updated_at OR DELETE ON public_pages FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION tell_person_of_change('pages');

-- Somebody who leaves a space loses what was shared with them because they were in it.
CREATE FUNCTION page_shares_forget_member() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    DELETE FROM page_shares s
     WHERE (s.user_id = OLD.user_id OR s.owner_id = OLD.user_id) AND s.user_id IS NOT NULL
       AND NOT EXISTS (SELECT 1 FROM memberships a JOIN memberships b USING (workspace_id)
                        WHERE a.user_id = s.user_id AND b.user_id = s.owner_id);
    DELETE FROM page_shares s
     WHERE s.owner_id = OLD.user_id AND s.workspace_id = OLD.workspace_id;
    RETURN NULL;
END $$;
CREATE TRIGGER memberships_leave_pages AFTER DELETE ON memberships
    FOR EACH ROW EXECUTE FUNCTION page_shares_forget_member();
