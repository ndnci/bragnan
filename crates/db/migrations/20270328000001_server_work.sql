-- What the server works on (ADR-0124): since when each job runs. `updated_at` moves with every heartbeat.
ALTER TABLE jobs ADD COLUMN started_at timestamptz;
UPDATE jobs SET started_at = updated_at WHERE status = 'running';
