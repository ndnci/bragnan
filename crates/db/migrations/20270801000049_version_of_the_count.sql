-- The count of installations (ADR-0125, amended): the version that was sent last, and the one that was tried last. When the
-- version that runs is another one, it is said at once under the same number, not at the end of the week.
ALTER TABLE install_count
    ADD COLUMN sent_version  text,
    ADD COLUMN tried_version text;
