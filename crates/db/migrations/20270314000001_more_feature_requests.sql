-- What is set up on a screen of Administration can be asked for too (ADR-0111): a web search service, the
-- voice service, a chat app, a science kit.
ALTER TABLE feature_requests DROP CONSTRAINT feature_requests_feature_check;
ALTER TABLE feature_requests ADD CONSTRAINT feature_requests_feature_check CHECK (feature IN (
    'code', 'internet', 'browser', 'app_builds', 'workshop', 'search', 'voice', 'chat_app', 'kit'
));
