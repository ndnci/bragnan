-- What fills the disk (ADR-0150): one row a day, the last reading of that day, for ninety days.
CREATE TABLE server_disk_readings (
    day         date PRIMARY KEY,
    read_at     timestamptz NOT NULL DEFAULT now(),
    used_bytes  bigint NOT NULL CHECK (used_bytes >= 0),
    total_bytes bigint NOT NULL CHECK (total_bytes >= 0),
    -- Bytes of each kind of thing (`bragnan_worker::disk_jobs::Kind`), the known ones only.
    parts       jsonb NOT NULL DEFAULT '{}'
);

-- Read and written by the worker and the administrators' screens on the owner's connection only.
ALTER TABLE server_disk_readings ENABLE ROW LEVEL SECURITY;
