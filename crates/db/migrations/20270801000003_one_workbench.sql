-- "Workbench, in one piece" was the workbench without a line (ADR-0156): who chose it, or an instance that starts with it, has
-- the workbench.
UPDATE users SET preferences = jsonb_set(preferences, '{layout}', '"workbench"') WHERE preferences ->> 'layout' = 'workbench-flow';
UPDATE instance_options SET value = 'workbench', updated_at = now()
 WHERE unit = 'home_layout' AND name = 'value' AND value = 'workbench-flow';
