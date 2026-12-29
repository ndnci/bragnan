-- Features that got a switch of their own, and start off (ADR-0238): one that somebody already uses here stays on
-- after the update. An administrator turns it off if they want to.
INSERT INTO instance_options (id, unit, name, value)
SELECT gen_random_uuid(), 'feature_' || f.id, 'value', 'on'
  FROM (VALUES
        ('ways_out',      EXISTS (SELECT FROM ways_out)),
        ('science_kits',  EXISTS (SELECT FROM instance_kits)),
        ('local_models',  EXISTS (SELECT FROM local_model_installs)),
        ('training',      EXISTS (SELECT FROM trainings)),
        ('github',        EXISTS (SELECT FROM github_apps) OR EXISTS (SELECT FROM github_accounts)),
        ('virtual_cards', EXISTS (SELECT FROM card_issuers)),
        ('custom_roles',  EXISTS (SELECT FROM roles WHERE key IS NULL))
       ) AS f (id, used)
 WHERE f.used
ON CONFLICT (unit, name) DO NOTHING;
