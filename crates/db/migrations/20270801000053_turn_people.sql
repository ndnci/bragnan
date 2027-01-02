-- Who takes turns (ADR-0308): accounts of this instance, chosen one by one or with everyone of a page or of a space, and what
-- each of them was told.

-- Those of `p_users` who take part under their account, and those a group brings: `page`, everyone who can open the page, or the
-- id of a shared space its owner is in. Nobody else: an account that shares nothing with the owner of the page is not there.
-- It reads the members of every space, so only the functions below and the worker call it.
CREATE FUNCTION page_turn_people(p_page uuid, p_with text[], p_users uuid[])
RETURNS TABLE (user_id uuid, name text, grouped boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    WITH p AS (SELECT id, tenant_id, user_id AS owner FROM pages WHERE id = p_page),
    near AS (
        SELECT m.user_id, bool_or(m.workspace_id::text = ANY (p_with)) AS grouped
          FROM p JOIN memberships o ON o.user_id = p.owner AND o.tenant_id = p.tenant_id
          JOIN workspaces w ON w.id = o.workspace_id AND w.kind <> 'personal'
          JOIN memberships m ON m.workspace_id = w.id
         GROUP BY m.user_id
    ),
    sees AS (
        SELECT p.owner AS user_id FROM p
        UNION SELECT s.user_id FROM p JOIN page_shares s ON s.page_id = p.id WHERE s.user_id IS NOT NULL
        UNION SELECT m.user_id FROM p JOIN page_shares s ON s.page_id = p.id
                JOIN memberships m ON m.workspace_id = s.workspace_id
    )
    SELECT u.id, u.display_name, coalesce(n.grouped, false) OR (s.user_id IS NOT NULL AND 'page' = ANY (p_with))
      FROM p JOIN users u ON u.tenant_id = p.tenant_id AND u.disabled_at IS NULL
      LEFT JOIN near n ON n.user_id = u.id
      LEFT JOIN sees s ON s.user_id = u.id
     WHERE (n.user_id IS NOT NULL OR s.user_id IS NOT NULL)
       AND (u.id = ANY (p_users) OR coalesce(n.grouped, false) OR (s.user_id IS NOT NULL AND 'page' = ANY (p_with)))
     ORDER BY u.created_at, u.id
$$;
REVOKE ALL ON FUNCTION page_turn_people(uuid, text[], uuid[]) FROM PUBLIC;

-- The same for whoever can open the page: their names are what the widget shows.
CREATE FUNCTION app_turn_people(p_page uuid, p_with text[], p_users uuid[])
RETURNS TABLE (user_id uuid, name text, grouped boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT t.* FROM page_turn_people(p_page, p_with, p_users) t WHERE app_page_access(p_page) IS NOT NULL
$$;
REVOKE ALL ON FUNCTION app_turn_people(uuid, text[], uuid[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_turn_people(uuid, text[], uuid[]) TO bragnan_app;

-- Whom the form of a widget offers: everyone of the page (no space), then everyone of each space that the person and the owner of
-- the page are both in. Only for who may change the page.
CREATE FUNCTION app_page_people(p_page uuid, p_query text, p_most int)
RETURNS TABLE (workspace_id uuid, workspace text, user_id uuid, name text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    WITH g AS (
        SELECT NULL::uuid AS id, NULL::text AS name, 'page' AS said
        UNION ALL
        SELECT w.id, w.name, w.id::text FROM pages p
          JOIN memberships o ON o.user_id = p.user_id AND o.tenant_id = p.tenant_id
          JOIN workspaces w ON w.id = o.workspace_id AND w.kind <> 'personal' AND w.id = ANY (app_workspaces())
         WHERE p.id = p_page
    )
    SELECT g.id, g.name, t.user_id, t.name FROM g
      CROSS JOIN LATERAL (
          SELECT x.user_id, x.name FROM page_turn_people(p_page, ARRAY[g.said], '{}') x
           WHERE x.grouped AND (p_query = '' OR strpos(lower(x.name), lower(p_query)) > 0) LIMIT p_most
      ) t
     WHERE app_page_access(p_page) IN ('own', 'change')
     ORDER BY g.id IS NOT NULL, lower(g.name), g.id
$$;
REVOKE ALL ON FUNCTION app_page_people(uuid, text, int) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_page_people(uuid, text, int) TO bragnan_app;

-- What one person wants to be told of one widget, and the last turn of theirs that they know of.
CREATE TABLE page_turn_notices (
    tile_id   uuid NOT NULL REFERENCES page_tiles(id) ON DELETE CASCADE,
    user_id   uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    tenant_id uuid NOT NULL,
    muted     boolean NOT NULL DEFAULT false,
    told      text,
    PRIMARY KEY (tile_id, user_id)
);
CREATE INDEX page_turn_notices_user_idx ON page_turn_notices (user_id);
ALTER TABLE page_turn_notices ENABLE ROW LEVEL SECURITY;
CREATE POLICY page_turn_notices_own ON page_turn_notices FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
        AND EXISTS (SELECT 1 FROM page_tiles t WHERE t.id = tile_id));
GRANT SELECT, INSERT, UPDATE ON page_turn_notices TO bragnan_app;

-- Somebody turned it off on one device: their others show it.
CREATE TRIGGER page_turn_notices_tell AFTER INSERT OR UPDATE OF muted ON page_turn_notices FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION tell_person_of_change('pages');

-- Who comes into a space or leaves it, and who is given a page or loses it, changes who takes turns: what is on screen is read again.
CREATE FUNCTION tell_of_turn_people() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    r record;
    v_page record;
    s record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    FOR v_page IN
        SELECT DISTINCT p.id, p.user_id FROM page_tiles t JOIN pages p ON p.id = t.page_id
         WHERE t.kind = 'turns' AND t.tenant_id = r.tenant_id AND (
               t.config -> 'with' ? r.workspace_id::text
               OR (t.config -> 'with' ? 'page'
                   AND EXISTS (SELECT 1 FROM page_shares x WHERE x.page_id = p.id AND x.workspace_id = r.workspace_id)))
    LOOP
        PERFORM pg_notify('bragnan_changes', 'pages:p:' || v_page.user_id);
        FOR s IN SELECT user_id, workspace_id FROM page_shares WHERE page_id = v_page.id LOOP
            PERFORM pg_notify('bragnan_changes', CASE WHEN s.user_id IS NOT NULL
                THEN 'pages:p:' || s.user_id ELSE 'pages:s:' || s.workspace_id END);
        END LOOP;
    END LOOP;
    RETURN NULL;
END $$;
CREATE TRIGGER memberships_tell_turns AFTER INSERT OR DELETE ON memberships FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_turn_people();
