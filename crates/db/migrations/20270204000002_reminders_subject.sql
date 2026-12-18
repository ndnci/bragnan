-- Setting a reminder makes the person's Reminders subject (ADR-0068) right away, so the inbox
-- shows where their coming reminders are before the first one goes off. The person may only
-- make that one theme for themselves; every other subject is filed by the notifications trigger.
CREATE POLICY subjects_owner_reminders ON subjects FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND key = 'reminders' AND name IS NULL);
GRANT INSERT (id, tenant_id, user_id, key) ON subjects TO bragnan_app;
