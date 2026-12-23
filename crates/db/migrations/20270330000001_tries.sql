-- What Bragnan tries again by itself (ADR-0127): a limited number of times, later and later, then no
-- more until something changes. One row for each thing that failed; none for what works.
CREATE TABLE tries (
    -- What is tried: its kind, then its identifier (`mail:<account>`, `python_runtime`).
    key         text PRIMARY KEY CHECK (char_length(key) <= 200),
    kind        text NOT NULL,
    failures    integer NOT NULL DEFAULT 1,
    -- Codes or the engine's words, never the content of what was tried.
    error       text NOT NULL DEFAULT '',
    first_at    timestamptz NOT NULL DEFAULT now(),
    last_at     timestamptz NOT NULL DEFAULT now(),
    -- Not before this moment. Null: not again until something changes.
    next_at     timestamptz,
    -- A new version may work where this one failed: its first look is not held back.
    version     text NOT NULL
);

-- Read and written by the worker and the administrators' screens on the owner's connection only.
ALTER TABLE tries ENABLE ROW LEVEL SECURITY;

-- A job whose worker died while it ran may be what killed it: it waits longer each time, and is given
-- up after the third.
ALTER TABLE jobs ADD COLUMN lost integer NOT NULL DEFAULT 0;

-- What the worker sees of the server it runs on: absent while the server is well.
CREATE TABLE host_strain (
    singleton   boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    since       timestamptz NOT NULL DEFAULT now(),
    seen_at     timestamptz NOT NULL DEFAULT now(),
    -- `load`, `memory` or `worker` (its own limit).
    cause       text NOT NULL,
    load        double precision NOT NULL,
    cores       integer NOT NULL,
    memory_free double precision NOT NULL
);
ALTER TABLE host_strain ENABLE ROW LEVEL SECURITY;
