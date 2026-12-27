-- Calls the assistant joins for a person (ADR-0222): Google Meet, Zoom, Teams, Jitsi. A job looks at the browser that is
-- there, a step at a time. No sound is kept. The words stay here only until they are in a file of the person.
CREATE TABLE attended_calls (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- The request that asked for it: its conversation gets the notes, and the engine for speech counts for it.
    run_id       uuid REFERENCES runs(id) ON DELETE SET NULL,
    -- The call of the tool that asked for it: asked again, it joins nothing twice.
    call_key     text NOT NULL,
    service      text NOT NULL CHECK (service IN ('jitsi', 'meet', 'zoom', 'teams')),
    host         text NOT NULL CHECK (char_length(host) <= 253),
    title        text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 200),
    state        text NOT NULL DEFAULT 'coming' CHECK (state IN ('coming', 'waiting', 'in', 'over')),
    -- The link, the password, the name and the greeting; erased when it is over.
    brief        jsonb,
    -- The browser, opened once.
    opened_at    timestamptz,
    session_id   text CHECK (char_length(session_id) <= 200),
    -- Why it is being left, in one word, then why it ended.
    leaves       text CHECK (char_length(leaves) <= 40),
    why          text CHECK (char_length(why) <= 40),
    -- What the page said when it was not joined.
    says         text CHECK (char_length(says) <= 400),
    -- What was said, as `[{at, text}]`, and the last part that was written down.
    lines        jsonb NOT NULL DEFAULT '[]',
    had          double precision,
    seconds      integer NOT NULL DEFAULT 0,
    -- Failures in a row, of the browser or of the engine for speech.
    failures     smallint NOT NULL DEFAULT 0,
    file_id      uuid REFERENCES files(id) ON DELETE SET NULL,
    notes_run_id uuid REFERENCES runs(id) ON DELETE SET NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    began_at     timestamptz,
    ended_at     timestamptz,
    UNIQUE (tenant_id, user_id, call_key),
    CHECK ((state = 'over') = (ended_at IS NOT NULL)),
    CHECK ((state = 'over') = (why IS NOT NULL))
);
CREATE INDEX attended_calls_recent ON attended_calls (tenant_id, user_id, created_at DESC);
-- One at a time.
CREATE UNIQUE INDEX attended_calls_one ON attended_calls (user_id) WHERE state <> 'over';

ALTER TABLE attended_calls ENABLE ROW LEVEL SECURITY;
CREATE POLICY attended_calls_own ON attended_calls FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON attended_calls TO bragnan_app;
