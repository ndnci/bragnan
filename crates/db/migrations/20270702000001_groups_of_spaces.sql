-- A group of a chat app tied to a shared space (ADR-0221).

-- The one space a transaction is about, when it is about one. What the assistant does for a group reaches nothing else, whatever
-- the person who asked has besides.
CREATE FUNCTION app_space() RETURNS uuid LANGUAGE sql STABLE AS
$$ SELECT nullif(current_setting('app.space', true), '')::uuid $$;

CREATE OR REPLACE FUNCTION app_workspaces() RETURNS uuid[] LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = public AS
$$ SELECT coalesce(array_agg(workspace_id), '{}') FROM memberships
   WHERE user_id = app_user() AND tenant_id = app_tenant() AND (app_space() IS NULL OR workspace_id = app_space()) $$;

CREATE OR REPLACE FUNCTION app_workspace_role(ws uuid) RETURNS member_role LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = public AS
$$ SELECT role FROM memberships WHERE workspace_id = ws AND user_id = app_user() AND tenant_id = app_tenant()
                                  AND (app_space() IS NULL OR ws = app_space()) $$;

-- Tied to a space, the assistant answers its members there, and only when it is called. A group whose space is gone is no
-- longer connected: it never becomes a group about the things of one person.
ALTER TABLE chat_groups
    ADD COLUMN space_id uuid REFERENCES workspaces(id) ON DELETE CASCADE,
    ADD CONSTRAINT chat_groups_space_called CHECK (space_id IS NULL OR NOT every_message);
CREATE INDEX chat_groups_space_idx ON chat_groups (space_id) WHERE space_id IS NOT NULL;

-- A conversation about a space, held in one of its groups: private (nothing of it is remembered, and it is deleted), and with the
-- files and the tasks of that space only.
ALTER TABLE conversations
    ADD COLUMN space_id uuid REFERENCES workspaces(id) ON DELETE SET NULL,
    ADD COLUMN place_id uuid REFERENCES chat_places(id) ON DELETE SET NULL,
    ADD CONSTRAINT conversations_space_private CHECK (space_id IS NULL OR private = 'blank');
CREATE INDEX conversations_space_idx ON conversations (space_id) WHERE space_id IS NOT NULL;
CREATE INDEX conversations_place_idx ON conversations (place_id) WHERE place_id IS NOT NULL;
