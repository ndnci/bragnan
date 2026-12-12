-- Outside content raises the bar for outgoing actions (ADR-0039).
--
-- An approval says why it was asked when the tool's own rule would have let the call run:
-- `outside_content` when the request had read a web page, an email, another service's answer or
-- an attached file before an action that sends something out.
ALTER TABLE approvals
    ADD COLUMN reason text CHECK (reason IS NULL OR reason = 'outside_content');

-- The sites the request's browser opened (allowed by the person's rules or approved), and the
-- site of the page it is on now: acting on a site it opened, or opening it again, needs no new
-- approval.
ALTER TABLE browser_sessions
    ADD COLUMN opened_hosts text[] NOT NULL DEFAULT '{}',
    ADD COLUMN current_host text CHECK (current_host IS NULL OR char_length(current_host) <= 253);
