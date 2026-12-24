-- Bragnan on a person's own computer (ADR-0144). Its session is of a kind of its own: it reaches the routes
-- of its orders and nothing else.
ALTER TYPE session_kind ADD VALUE IF NOT EXISTS 'computer';

CREATE TABLE computers (
    -- Its session: a computer that is disconnected is a session that is revoked.
    id          uuid PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- How its paths are read.
    system      text NOT NULL CHECK (system IN ('linux', 'macos', 'windows')),
    version     text NOT NULL DEFAULT '' CHECK (char_length(version) <= 60),
    -- What was chosen on the computer, as it says it. Only to propose and to show: the computer decides.
    rights      jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(rights) = 'object'),
    paused      boolean NOT NULL DEFAULT false,
    -- The connection that receives its orders: the last one opened.
    stream      uuid,
    seen_at     timestamptz NOT NULL DEFAULT now(),
    -- The number of its last order.
    last_number bigint NOT NULL DEFAULT 0,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX computers_user_idx ON computers (user_id);

CREATE TABLE computer_orders (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    computer_id uuid NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
    run_id      uuid REFERENCES runs(id) ON DELETE SET NULL,
    -- What was asked, in one line, without the content of a file.
    line        text NOT NULL,
    -- What to do and what came back: only until the assistant has read it.
    what        jsonb,
    answer      jsonb,
    approved    boolean NOT NULL,
    outside     boolean NOT NULL,
    -- Given when the computer takes it, with its signature.
    number      bigint,
    taken_at    timestamptz,
    -- The last time that the request it comes from said it waits for it.
    wanted_at   timestamptz NOT NULL DEFAULT now(),
    -- How it ended, in one word.
    outcome     text CHECK (char_length(outcome) <= 40),
    closed_at   timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now(),
    CHECK ((number IS NULL) = (taken_at IS NULL)),
    CHECK ((closed_at IS NULL) = (outcome IS NULL)),
    CHECK (closed_at IS NULL OR (what IS NULL AND answer IS NULL))
);
CREATE UNIQUE INDEX computer_orders_number ON computer_orders (computer_id, number) WHERE number IS NOT NULL;
CREATE INDEX computer_orders_waiting ON computer_orders (computer_id, created_at) WHERE closed_at IS NULL;
CREATE INDEX computer_orders_told ON computer_orders (computer_id, created_at DESC);
CREATE INDEX computer_orders_run ON computer_orders (run_id) WHERE run_id IS NOT NULL;

ALTER TABLE computers ENABLE ROW LEVEL SECURITY;
ALTER TABLE computer_orders ENABLE ROW LEVEL SECURITY;
CREATE POLICY computers_own ON computers FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY computer_orders_own ON computer_orders FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE ON computers TO bragnan_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON computer_orders TO bragnan_app;

-- A computer connected by a program that was signed in there goes with that program. One that is disconnected
-- hears it at once, and stops what it was doing.
CREATE FUNCTION session_of_computer_ends() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.kind::text = 'computer' THEN
        PERFORM pg_notify('bragnan_computers', NEW.id::text);
    ELSE
        UPDATE sessions SET revoked_at = NEW.revoked_at
         WHERE device_session_id = NEW.id AND kind::text = 'computer' AND revoked_at IS NULL;
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER sessions_computer_ends AFTER UPDATE OF revoked_at ON sessions FOR EACH ROW
    WHEN (NEW.revoked_at IS NOT NULL AND OLD.revoked_at IS NULL)
    EXECUTE FUNCTION session_of_computer_ends();
