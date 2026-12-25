-- A link that shows an answer, or a whole conversation, to someone without an account (ADR-0158). It holds a copy
-- made when the link is: what is written later in the conversation is never behind it, and nobody who opens it
-- reaches the account. Only a hash of its token is stored. Stopping it deletes it, with its copy.
CREATE TABLE answer_links (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    created_by  uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- Forgetting the request forgets what was shown of it.
    run_id      uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    token_hash  bytea NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    title       text NOT NULL,
    locale      text NOT NULL,
    -- [{ "question": "…", "answer": "…" }], oldest first.
    exchanges   jsonb NOT NULL CHECK (jsonb_typeof(exchanges) = 'array'),
    opened      integer NOT NULL DEFAULT 0,
    expires_at  timestamptz NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX answer_links_mine ON answer_links (created_by, created_at DESC);
CREATE INDEX answer_links_run ON answer_links (run_id);
CREATE INDEX answer_links_expires ON answer_links (expires_at);

ALTER TABLE answer_links ENABLE ROW LEVEL SECURITY;
CREATE POLICY answer_links_own ON answer_links FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND created_by = app_user())
    WITH CHECK (tenant_id = app_tenant() AND created_by = app_user()
                AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));
GRANT SELECT, INSERT, DELETE ON answer_links TO bragnan_app;

-- As before (20270302000001), and the links to answers of whoever is deactivated go too.
CREATE OR REPLACE FUNCTION admin_set_user_active(p_user uuid, p_active boolean) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_revoked integer := 0;
    n integer;
BEGIN
    PERFORM admin_lock_account(p_user);
    IF p_active THEN
        UPDATE users SET disabled_at = NULL, updated_at = now() WHERE id = p_user;
        RETURN 0;
    END IF;
    UPDATE users SET disabled_at = coalesce(disabled_at, now()), updated_at = now() WHERE id = p_user;
    UPDATE sessions SET revoked_at = now() WHERE user_id = p_user AND revoked_at IS NULL;
    GET DIAGNOSTICS n = ROW_COUNT;
    v_revoked := v_revoked + n;
    UPDATE api_tokens SET revoked_at = now() WHERE user_id = p_user AND revoked_at IS NULL;
    GET DIAGNOSTICS n = ROW_COUNT;
    v_revoked := v_revoked + n;
    UPDATE file_links SET revoked_at = now() WHERE created_by = p_user AND revoked_at IS NULL;
    GET DIAGNOSTICS n = ROW_COUNT;
    v_revoked := v_revoked + n;
    DELETE FROM answer_links WHERE created_by = p_user;
    GET DIAGNOSTICS n = ROW_COUNT;
    v_revoked := v_revoked + n + admin_revoke_invitations(p_user, NULL);
    RETURN v_revoked;
END $$;
