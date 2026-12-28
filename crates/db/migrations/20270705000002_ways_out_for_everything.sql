-- More can go through a way out (ADR-0137): the searches, emails, calendars and models. Each can have a rule of its
-- own, and the person says what happens when the way out fails.
ALTER TABLE ways_out DROP CONSTRAINT ways_out_uses_check;
ALTER TABLE ways_out ADD CONSTRAINT ways_out_uses_check CHECK (
    uses <@ ARRAY['pages', 'browser', 'searches', 'apis', 'code', 'mail', 'calendars', 'models']);
ALTER TABLE ways_out
    ALTER COLUMN uses SET DEFAULT '{pages,browser,searches}',
    -- The uses that do not follow `rule`: {"models": "always"}.
    ADD COLUMN own_rules jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(own_rules) = 'object'),
    -- When it fails: `stop` and say why, or go out by the `server`.
    ADD COLUMN on_failure text NOT NULL DEFAULT 'stop' CHECK (on_failure IN ('stop', 'server'));
-- A list of sites is asked for by `rule`, or by one of `own_rules`: the server checks it.
ALTER TABLE ways_out DROP CONSTRAINT ways_out_sites_named;
-- What reads pages searches for them too: nothing changes where the server's own searches are answered.
UPDATE ways_out SET uses = array_append(uses, 'searches') WHERE 'pages' = ANY (uses);
