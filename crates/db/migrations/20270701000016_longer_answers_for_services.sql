-- A call to a connected service can be allowed for longer, by itself or with everything of that service (ADR-0225):
-- the card says which service, and whether "always, everything" covers this call. `approval_grants.kind` takes one more
-- form, `service:<id>`.
-- Both keep the title of the tool: those of a service are not in the list of Bragnan's own.
ALTER TABLE approval_grants ADD COLUMN title text CHECK (char_length(title) <= 300);
ALTER TABLE approvals
    ADD COLUMN tool_title text CHECK (char_length(tool_title) <= 300),
    ADD COLUMN service_id uuid,
    ADD COLUMN service_name text CHECK (char_length(service_name) <= 200),
    ADD COLUMN service_always boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT approvals_service_check CHECK ((service_id IS NULL) = (service_name IS NULL));
