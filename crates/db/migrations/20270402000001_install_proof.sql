-- What was sent last with the count of installations (ADR-0125): the week, and the proof made for it. The
-- screen shows them, as it shows the rest of the message.
ALTER TABLE install_count
    ADD COLUMN week  text,
    ADD COLUMN proof bigint;
