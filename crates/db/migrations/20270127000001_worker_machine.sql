-- What each worker can do and the machine it runs on (ADR-0062): whether it can run local models
-- of memory search, its processor cores and its memory. The API shows it to administrators, since
-- the worker is the program that runs the models.
ALTER TABLE worker_heartbeats ADD COLUMN machine jsonb NOT NULL DEFAULT '{}';
