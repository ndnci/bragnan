-- What concerns the catalog (`apps.request`, `apps.request_settled`, `apps.publication_settled`) is told
-- with what is said of apps: it was filed under "general", for want of the plural.
CREATE OR REPLACE FUNCTION subject_key(p_kind text, p_subject jsonb) RETURNS text LANGUAGE sql IMMUTABLE AS $$
SELECT CASE
    WHEN p_kind LIKE 'approval.%' OR p_kind = 'automation.approval' THEN 'approvals'
    WHEN p_kind LIKE 'reminder.%' OR p_kind = 'task.reminder' THEN 'reminders'
    WHEN p_subject->>'kind' = 'automation'
         AND coalesce(p_subject->>'id', '') ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
        THEN 'automation:' || (p_subject->>'id')
    WHEN p_kind LIKE 'task.%' THEN 'tasks'
    WHEN p_kind LIKE 'person.%' THEN 'people'
    WHEN p_kind LIKE 'file.%' THEN 'files'
    WHEN p_kind LIKE 'app.%' OR p_kind LIKE 'apps.%' OR p_kind LIKE 'skill.%' THEN 'apps'
    WHEN p_kind LIKE 'github.%' THEN 'github'
    WHEN p_kind LIKE 'instance.%' OR p_kind LIKE 'registry.%' THEN 'system'
    ELSE 'general'
END $$;
