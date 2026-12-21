-- Chat apps (ADR-0101): which ones exist is the registry of `bragnan_channels` (`ALL`), checked by
-- the server when a link code is made, no longer a list in the database. A chat app's name stays
-- a short word.
ALTER TABLE chat_links DROP CONSTRAINT chat_links_channel_check;
ALTER TABLE chat_links ADD CONSTRAINT chat_links_channel_check CHECK (channel ~ '^[a-z][a-z_]{1,29}$');
ALTER TABLE chat_link_codes DROP CONSTRAINT chat_link_codes_channel_check;
ALTER TABLE chat_link_codes ADD CONSTRAINT chat_link_codes_channel_check
    CHECK (channel ~ '^[a-z][a-z_]{1,29}$');
ALTER TABLE chat_updates ADD CONSTRAINT chat_updates_channel_check CHECK (channel ~ '^[a-z][a-z_]{1,29}$');

-- A subject's thread in a chat: a Telegram topic is a number, other chat apps name theirs with text.
ALTER TABLE chat_subject_threads ALTER COLUMN thread_id TYPE text USING thread_id::text;
ALTER TABLE chat_subject_threads ADD CONSTRAINT chat_subject_threads_thread_check
    CHECK (length(thread_id) BETWEEN 1 AND 200);
