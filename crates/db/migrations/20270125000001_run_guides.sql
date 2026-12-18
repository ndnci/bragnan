-- Whether the screen a request was written on can show a guide (`show_in_app`, ADR-0059): the web
-- app can; a chat, an automation, the phone app or another API client cannot.
ALTER TABLE runs ADD COLUMN shows_guides boolean NOT NULL DEFAULT false;
