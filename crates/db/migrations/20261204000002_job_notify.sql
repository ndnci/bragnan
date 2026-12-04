-- Wake idle workers when a job becomes available. NOTIFY is delivered at commit, so a job is never
-- announced before it is visible (transactional outbox semantics).
CREATE FUNCTION notify_job_inserted() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('bragnan_jobs', NEW.queue);
    RETURN NULL;
END $$;

CREATE TRIGGER jobs_notify AFTER INSERT ON jobs FOR EACH ROW EXECUTE FUNCTION notify_job_inserted();
