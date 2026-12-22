-- Level 2 of training (ADR-0114): a small model taught one task with examples a larger one wrote, and
-- that the person read. The training itself is done by a service.

-- Requests Bragnan makes to write examples: theirs are neither remembered nor learned from.
ALTER TABLE runs DROP CONSTRAINT runs_trigger_check;
ALTER TABLE runs ADD CONSTRAINT runs_trigger_check
    CHECK (trigger IN ('user', 'automation', 'channel', 'system', 'mcp', 'import', 'learning', 'teaching'));

CREATE TABLE teachings (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name            text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
    -- What the model must do, in the person's words: the instructions it is trained with.
    task            text NOT NULL CHECK (char_length(task) BETWEEN 1 AND 4000),
    status          text NOT NULL DEFAULT 'writing'
                    CHECK (status IN ('writing', 'review', 'sending', 'training', 'ready', 'failed', 'stopped')),
    -- How many examples to write.
    wanted          integer NOT NULL CHECK (wanted BETWEEN 1 AND 500),
    -- The model that wrote them.
    teacher         text CHECK (char_length(teacher) <= 300),
    -- The archived conversation its requests are in.
    conversation_id uuid REFERENCES conversations(id) ON DELETE SET NULL,
    -- Where it is trained, from what, and for how much at most (millionths of a US dollar).
    service         text CHECK (service IN ('together', 'localai')),
    base_model      text CHECK (char_length(base_model) <= 200),
    limit_micros    bigint CHECK (limit_micros > 0),
    -- What the service said it would cost.
    price_micros    bigint CHECK (price_micros >= 0),
    remote_file     text CHECK (char_length(remote_file) <= 1000),
    -- Set just before the service is asked to start: an answer that is lost is looked for in its list, so
    -- that nothing is ever started, and paid, twice.
    asked_at        timestamptz,
    remote_job      text CHECK (char_length(remote_job) <= 200),
    -- Its line in teaching_costs.
    cost_id         uuid,
    -- Stopped here, not yet there.
    to_cancel       boolean NOT NULL DEFAULT false,
    -- Since when the service does not answer.
    away_since      timestamptz,
    progress        smallint CHECK (progress BETWEEN 0 AND 100),
    -- The name the service gives the result.
    model           text CHECK (char_length(model) <= 300),
    -- Why it failed, or something to know: a code, whose text is in the app.
    error           text CHECK (length(error) <= 60),
    -- What the service said, in its own words.
    error_detail    text CHECK (char_length(error_detail) <= 500),
    created_at      timestamptz NOT NULL DEFAULT now(),
    sent_at         timestamptz,
    finished_at     timestamptz
);
CREATE INDEX teachings_person_idx ON teachings (user_id, created_at DESC);
-- One at a time for each person.
CREATE UNIQUE INDEX teachings_one_at_a_time ON teachings (user_id)
    WHERE status IN ('writing', 'sending', 'training');

ALTER TABLE teachings ENABLE ROW LEVEL SECURITY;
CREATE POLICY teachings_own ON teachings FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON teachings TO bragnan_app;

CREATE TABLE teaching_examples (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    teaching_id     uuid NOT NULL REFERENCES teachings(id) ON DELETE CASCADE,
    question        text NOT NULL CHECK (char_length(question) BETWEEN 1 AND 8000),
    answer          text NOT NULL CHECK (char_length(answer) BETWEEN 1 AND 8000),
    -- Left out by the person when false.
    kept            boolean NOT NULL DEFAULT true,
    source          text NOT NULL CHECK (source IN ('model', 'person')),
    created_at      timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX teaching_examples_teaching_idx ON teaching_examples (teaching_id, created_at, id);
-- The same question is asked once.
CREATE UNIQUE INDEX teaching_examples_question ON teaching_examples (teaching_id, md5(question));

ALTER TABLE teaching_examples ENABLE ROW LEVEL SECURITY;
CREATE POLICY teaching_examples_own ON teaching_examples FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON teaching_examples TO bragnan_app;

-- What trainings were announced to cost on the account of the instance. It outlives the training and the
-- person, so that deleting one does not give its money back.
CREATE TABLE teaching_costs (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid REFERENCES users(id) ON DELETE SET NULL,
    price_micros  bigint NOT NULL CHECK (price_micros >= 0),
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX teaching_costs_time_idx ON teaching_costs (tenant_id, created_at);
-- Only the functions below read and write it.
ALTER TABLE teaching_costs ENABLE ROW LEVEL SECURITY;

-- Everyone's, over thirty days: one number.
CREATE FUNCTION teachings_spent() RETURNS bigint
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT coalesce(sum(price_micros), 0)::bigint FROM teaching_costs
    WHERE tenant_id = app_tenant() AND created_at > now() - interval '30 days'
$$;

-- Counts a price, unless everyone together would go over `cap`. Two people never pass at the same time.
CREATE FUNCTION teachings_spend(p_id uuid, p_price bigint, p_cap bigint) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF app_tenant() IS NULL OR app_user() IS NULL OR p_price < 0 THEN
        RETURN false;
    END IF;
    PERFORM pg_advisory_xact_lock(hashtext('teachings_spend'), hashtext(app_tenant()::text));
    IF teachings_spent() + p_price > p_cap THEN
        RETURN false;
    END IF;
    INSERT INTO teaching_costs (id, tenant_id, user_id, price_micros)
    VALUES (p_id, app_tenant(), app_user(), p_price) ON CONFLICT (id) DO NOTHING;
    RETURN true;
END
$$;

-- The service did not start it: nothing is owed.
CREATE FUNCTION teachings_unspend(p_id uuid) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    DELETE FROM teaching_costs WHERE id = p_id AND tenant_id = app_tenant() AND user_id = app_user()
$$;
REVOKE ALL ON FUNCTION teachings_spent(), teachings_spend(uuid, bigint, bigint), teachings_unspend(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION teachings_spent(), teachings_spend(uuid, bigint, bigint), teachings_unspend(uuid)
    TO bragnan_app;
