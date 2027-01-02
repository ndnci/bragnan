-- The assistant proposes to put back in somebody's menus a feature they hid (ADR-0238, ADR-0140): theirs alone, like a
-- setting of their own.
ALTER TABLE proposals
    DROP CONSTRAINT proposals_kind_check,
    DROP CONSTRAINT proposals_check,
    DROP CONSTRAINT proposals_check1,
    ADD CONSTRAINT proposals_kind_check CHECK (kind IN ('feature', 'instance', 'personal', 'part', 'show')),
    ADD CONSTRAINT proposals_own_check CHECK ((kind IN ('personal', 'show')) = (capability IS NULL)),
    ADD CONSTRAINT proposals_own_asked_check CHECK (kind NOT IN ('personal', 'show') OR status <> 'asked');
