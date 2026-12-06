-- Workers report that they are alive (H-001), so the Health center can tell a stopped worker from
-- an idle one. System table: no tenant data, not reachable by the app role.

CREATE TABLE worker_heartbeats (
    worker_id     text PRIMARY KEY CHECK (length(worker_id) BETWEEN 1 AND 200),
    queues        text[] NOT NULL,
    version       text NOT NULL,
    started_at    timestamptz NOT NULL DEFAULT now(),
    last_seen_at  timestamptz NOT NULL DEFAULT now()
);
