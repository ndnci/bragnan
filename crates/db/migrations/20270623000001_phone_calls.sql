-- Phone calls placed for a person (ADR-0205): what the worker that asks for one and the server that holds it share.
-- What was to be said, what was said and what came of it are erased once the request has read them.
CREATE TABLE phone_calls (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    run_id      uuid REFERENCES runs(id) ON DELETE SET NULL,
    -- The call of the tool that asked for it: asked again, it places no other one.
    call_key    text NOT NULL,
    number      text NOT NULL CHECK (number ~ '^\+[1-9][0-9]{7,14}$'),
    state       text NOT NULL CHECK (state IN ('ringing', 'talking', 'over')),
    -- SHA-256 of the word that opens it, once.
    word_hash   bytea NOT NULL,
    -- Its name at Twilio.
    sid         text CHECK (char_length(sid) <= 64),
    brief       jsonb,
    -- How it ended, in one word.
    why         text CHECK (char_length(why) <= 40),
    result      text,
    said        text,
    created_at  timestamptz NOT NULL DEFAULT now(),
    began_at    timestamptz,
    ended_at    timestamptz,
    UNIQUE (tenant_id, user_id, call_key),
    CHECK ((state = 'over') = (ended_at IS NOT NULL)),
    CHECK ((state = 'over') = (why IS NOT NULL))
);
CREATE INDEX phone_calls_recent ON phone_calls (tenant_id, user_id, created_at DESC);

ALTER TABLE phone_calls ENABLE ROW LEVEL SECURITY;
CREATE POLICY phone_calls_own ON phone_calls FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON phone_calls TO bragnan_app;
