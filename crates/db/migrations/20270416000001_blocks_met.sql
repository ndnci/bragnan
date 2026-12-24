-- What was full lately (ADR-0142): one row for each kind that administrators hear of when it happens often.
CREATE TABLE blocks_met (
    -- `bragnan_core::blocks::Kind`.
    kind        text PRIMARY KEY,
    -- How many times since then: counted again from one when a day has passed.
    since       timestamptz NOT NULL DEFAULT now(),
    times       integer NOT NULL DEFAULT 1,
    last_at     timestamptz NOT NULL DEFAULT now(),
    -- What the limit was, and what this server could take, the last time.
    at_limit    integer,
    recommended integer,
    -- When administrators were told.
    told_at     timestamptz
);

-- Read and written by the worker and the administrators' screens on the owner's connection only.
ALTER TABLE blocks_met ENABLE ROW LEVEL SECURITY;
