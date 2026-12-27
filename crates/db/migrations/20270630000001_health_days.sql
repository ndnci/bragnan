-- Health data (ADR-0217): what the health app of a person's phone says of each day, for them alone. One line for each day
-- and each kind of phone: sums and averages, never the measures themselves.
CREATE TABLE health_days (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- Where it comes from: Health of an iPhone, or Health Connect.
    source        text NOT NULL CHECK (source IN ('apple', 'android')),
    day           date NOT NULL,
    steps         integer CHECK (steps BETWEEN 0 AND 200000),
    -- The night that ended this day.
    sleep_minutes integer CHECK (sleep_minutes BETWEEN 0 AND 1440),
    -- Beats a minute.
    heart_low     integer CHECK (heart_low BETWEEN 20 AND 300),
    heart_high    integer CHECK (heart_high BETWEEN 20 AND 300),
    heart_average integer CHECK (heart_average BETWEEN 20 AND 300),
    heart_resting integer CHECK (heart_resting BETWEEN 20 AND 300),
    -- Kilograms.
    weight        numeric(6, 2) CHECK (weight BETWEEN 1 AND 700),
    -- [{"kind": "running", "minutes": 42}]
    workouts      jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(workouts) = 'array'),
    sent_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, user_id, source, day)
);
CREATE INDEX health_days_day_idx ON health_days (tenant_id, user_id, day DESC);

ALTER TABLE health_days ENABLE ROW LEVEL SECURITY;
CREATE POLICY health_days_own ON health_days FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON health_days TO bragnan_app;
