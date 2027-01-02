-- Homes (ADR-0309): what somebody connected in a home, arranged, and the people and spaces they let in.

CREATE TABLE homes (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    -- Who made it: the only one who may delete it, or say who manages it.
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name        text NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
    -- The number of the next system connected to it: one that was taken off gives its own to nobody.
    next_hub    smallint NOT NULL DEFAULT 1,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, user_id, id)
);

CREATE TABLE home_shares (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    home_id      uuid NOT NULL,
    tenant_id    uuid NOT NULL,
    owner_id     uuid NOT NULL,
    -- One person, or everybody in a space.
    user_id      uuid REFERENCES users(id) ON DELETE CASCADE,
    workspace_id uuid REFERENCES workspaces(id) ON DELETE CASCADE,
    -- See how the devices are; command them too; or also connect systems, arrange the devices and let people in.
    role         text NOT NULL CHECK (role IN ('see', 'command', 'manage')),
    created_at   timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(user_id, workspace_id) = 1),
    CHECK (user_id IS DISTINCT FROM owner_id),
    UNIQUE (home_id, user_id),
    UNIQUE (home_id, workspace_id),
    FOREIGN KEY (tenant_id, owner_id, home_id) REFERENCES homes(tenant_id, user_id, id) ON DELETE CASCADE
);
CREATE INDEX home_shares_user_idx ON home_shares (user_id) WHERE user_id IS NOT NULL;
CREATE INDEX home_shares_workspace_idx ON home_shares (workspace_id) WHERE workspace_id IS NOT NULL;

-- The systems of a home: each is a connection of who connected it, with their key, which nobody else reads.
CREATE TABLE home_hubs (
    home_id       uuid NOT NULL REFERENCES homes(id) ON DELETE CASCADE,
    number        smallint NOT NULL CHECK (number > 0),
    tenant_id     uuid NOT NULL,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    connection_id uuid NOT NULL REFERENCES api_connections(id) ON DELETE CASCADE,
    created_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (home_id, number),
    UNIQUE (home_id, connection_id)
);
CREATE INDEX home_hubs_user_idx ON home_hubs (user_id);
CREATE INDEX home_hubs_connection_idx ON home_hubs (connection_id);

-- How a device is shown in this home, when that is not as its system says: `1/light.kitchen`, the system and its own id.
CREATE TABLE home_devices (
    home_id   uuid NOT NULL REFERENCES homes(id) ON DELETE CASCADE,
    device    text NOT NULL CHECK (length(device) BETWEEN 3 AND 300),
    tenant_id uuid NOT NULL,
    name      text CHECK (length(name) BETWEEN 1 AND 80),
    room      text CHECK (length(room) BETWEEN 1 AND 80),
    hidden    boolean NOT NULL DEFAULT false,
    PRIMARY KEY (home_id, device)
);

-- What somebody may do in a home: own, manage, command, see, or NULL. It reads the shares and the members of every space, so
-- only the functions below call it.
CREATE FUNCTION home_access_of(p_home uuid, p_user uuid) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT CASE
        WHEN h.user_id = p_user THEN 'own'
        ELSE (SELECT s.role FROM home_shares s
               WHERE s.home_id = h.id
                 AND (s.user_id = p_user
                      OR s.workspace_id IN (SELECT m.workspace_id FROM memberships m WHERE m.user_id = p_user))
               ORDER BY array_position(ARRAY['manage', 'command', 'see'], s.role) LIMIT 1)
    END
    FROM homes h WHERE h.id = p_home
$$;
REVOKE ALL ON FUNCTION home_access_of(uuid, uuid) FROM PUBLIC;

CREATE FUNCTION app_home_access(p_home uuid) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT home_access_of(h.id, app_user()) FROM homes h WHERE h.id = p_home AND h.tenant_id = app_tenant()
$$;
REVOKE ALL ON FUNCTION app_home_access(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_home_access(uuid) TO bragnan_app;

-- The systems of a home for whoever may open it: what they are called, never where they are nor their key.
CREATE FUNCTION app_home_hubs(p_home uuid)
RETURNS TABLE (number smallint, user_id uuid, connection_id uuid, name text, service text, changes boolean, connected_by text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT h.number, h.user_id, h.connection_id, c.name, coalesce(c.setup->>'service', ''), c.allow_changes, u.display_name
      FROM home_hubs h
      JOIN api_connections c ON c.id = h.connection_id AND c.user_id = h.user_id
      JOIN users u ON u.id = h.user_id
     WHERE h.home_id = p_home AND app_home_access(p_home) IS NOT NULL
     ORDER BY h.number
$$;
REVOKE ALL ON FUNCTION app_home_hubs(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_home_hubs(uuid) TO bragnan_app;

ALTER TABLE homes ENABLE ROW LEVEL SECURITY;
CREATE POLICY homes_read ON homes FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_home_access(id) IS NOT NULL));
CREATE POLICY homes_insert ON homes FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY homes_update ON homes FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND app_home_access(id) IN ('own', 'manage'))
    WITH CHECK (tenant_id = app_tenant());
CREATE POLICY homes_delete ON homes FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, DELETE ON homes TO bragnan_app;
-- Nobody gives a home to somebody else, nor takes one.
GRANT UPDATE (name, next_hub, updated_at) ON homes TO bragnan_app;

ALTER TABLE home_shares ENABLE ROW LEVEL SECURITY;
CREATE POLICY home_shares_read ON home_shares FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND app_home_access(home_id) IS NOT NULL);
-- Who manages a home lets people in, among those of their own shared spaces; only its owner makes somebody else manage it.
CREATE POLICY home_shares_insert ON home_shares FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant()
        AND (app_home_access(home_id) = 'own' OR (app_home_access(home_id) = 'manage' AND role <> 'manage'))
        AND (workspace_id IS NULL OR (workspace_id = ANY (app_workspaces())
             AND EXISTS (SELECT 1 FROM workspaces w WHERE w.id = workspace_id AND w.kind <> 'personal')))
        AND (user_id IS NULL OR EXISTS (SELECT 1 FROM memberships m
             WHERE m.user_id = home_shares.user_id AND m.workspace_id = ANY (app_workspaces()))));
CREATE POLICY home_shares_update ON home_shares FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant()
        AND (app_home_access(home_id) = 'own' OR (app_home_access(home_id) = 'manage' AND role <> 'manage')))
    WITH CHECK (tenant_id = app_tenant() AND (app_home_access(home_id) = 'own' OR role <> 'manage'));
-- Somebody who was let in leaves by themselves.
CREATE POLICY home_shares_delete ON home_shares FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant()
        AND (app_home_access(home_id) = 'own' OR user_id = app_user()
             OR (app_home_access(home_id) = 'manage' AND role <> 'manage')));
GRANT SELECT, INSERT, DELETE ON home_shares TO bragnan_app;
GRANT UPDATE (role) ON home_shares TO bragnan_app;

ALTER TABLE home_hubs ENABLE ROW LEVEL SECURITY;
CREATE POLICY home_hubs_read ON home_hubs FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND app_home_access(home_id) IS NOT NULL);
-- With a connection of one's own only.
CREATE POLICY home_hubs_insert ON home_hubs FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND app_home_access(home_id) IN ('own', 'manage')
        AND EXISTS (SELECT 1 FROM api_connections c WHERE c.id = connection_id AND c.user_id = app_user()));
CREATE POLICY home_hubs_delete ON home_hubs FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_home_access(home_id) IN ('own', 'manage')));
GRANT SELECT, INSERT, DELETE ON home_hubs TO bragnan_app;

ALTER TABLE home_devices ENABLE ROW LEVEL SECURITY;
CREATE POLICY home_devices_read ON home_devices FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND app_home_access(home_id) IS NOT NULL);
CREATE POLICY home_devices_write ON home_devices FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_home_access(home_id) IN ('own', 'manage'))
    WITH CHECK (tenant_id = app_tenant() AND app_home_access(home_id) IN ('own', 'manage'));
GRANT SELECT, INSERT, UPDATE, DELETE ON home_devices TO bragnan_app;

-- Somebody who no longer manages a home takes their systems with them: their key serves nobody they cannot see.
CREATE FUNCTION home_hubs_forget(p_home uuid) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    DELETE FROM home_hubs h
     WHERE h.home_id = p_home AND coalesce(home_access_of(h.home_id, h.user_id), '') NOT IN ('own', 'manage')
$$;
REVOKE ALL ON FUNCTION home_hubs_forget(uuid) FROM PUBLIC;
CREATE FUNCTION home_shares_changed() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    PERFORM home_hubs_forget(OLD.home_id);
    RETURN NULL;
END $$;
CREATE TRIGGER home_shares_forget_hubs AFTER UPDATE OR DELETE ON home_shares
    FOR EACH ROW EXECUTE FUNCTION home_shares_changed();

-- Somebody who leaves a space loses what was shared with them because they were in it.
CREATE FUNCTION home_shares_forget_member() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    DELETE FROM home_shares s
     WHERE (s.user_id = OLD.user_id OR s.owner_id = OLD.user_id) AND s.user_id IS NOT NULL
       AND NOT EXISTS (SELECT 1 FROM memberships a JOIN memberships b USING (workspace_id)
                        WHERE a.user_id = s.user_id AND b.user_id = s.owner_id);
    DELETE FROM home_shares s
     WHERE s.owner_id = OLD.user_id AND s.workspace_id = OLD.workspace_id;
    PERFORM home_hubs_forget(h.home_id) FROM (SELECT DISTINCT home_id FROM home_hubs WHERE user_id = OLD.user_id) h;
    RETURN NULL;
END $$;
CREATE TRIGGER memberships_leave_homes AFTER DELETE ON memberships
    FOR EACH ROW EXECUTE FUNCTION home_shares_forget_member();

-- Told as they change to everyone who may open the home.
CREATE FUNCTION tell_of_home() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    r record;
    v_home uuid;
    s record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    IF TG_TABLE_NAME = 'homes' THEN v_home := r.id; ELSE v_home := r.home_id; END IF;
    FOR s IN SELECT 'p:' || user_id AS who FROM homes WHERE id = v_home
             UNION SELECT CASE WHEN user_id IS NULL THEN 's:' || workspace_id ELSE 'p:' || user_id END
                     FROM home_shares WHERE home_id = v_home LOOP
        PERFORM pg_notify('bragnan_changes', 'homes:' || s.who);
    END LOOP;
    -- Whoever it is no longer for is told too.
    IF TG_OP = 'DELETE' AND TG_TABLE_NAME = 'homes' THEN
        PERFORM pg_notify('bragnan_changes', 'homes:p:' || r.user_id);
    ELSIF TG_OP = 'DELETE' AND TG_TABLE_NAME = 'home_shares' THEN
        IF r.user_id IS NULL THEN
            PERFORM pg_notify('bragnan_changes', 'homes:s:' || r.workspace_id);
        ELSE
            PERFORM pg_notify('bragnan_changes', 'homes:p:' || r.user_id);
        END IF;
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER homes_tell AFTER INSERT OR UPDATE OR DELETE ON homes FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_home();
CREATE TRIGGER home_shares_tell AFTER INSERT OR UPDATE OR DELETE ON home_shares FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_home();
CREATE TRIGGER home_hubs_tell AFTER INSERT OR UPDATE OR DELETE ON home_hubs FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_home();
CREATE TRIGGER home_devices_tell AFTER INSERT OR UPDATE OR DELETE ON home_devices FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_home();
