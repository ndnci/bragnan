-- Vault access history: the owner of a secret reads every audit entry about it, including the
-- reveals of the people they shared it with. Others still read only their own entries.

CREATE POLICY audit_read_owned_secret ON audit_log FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND target_type = 'secret'
           AND EXISTS (SELECT 1 FROM secrets s WHERE s.id::text = target_id AND s.owner_user_id = app_user()));

CREATE INDEX audit_log_target_idx ON audit_log (target_type, target_id) WHERE target_type IS NOT NULL;
