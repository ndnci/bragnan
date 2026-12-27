-- Talking with a model in real time (ADR-0203): with which service, which of its models and which of its voices.
-- Empty: the first service that can, and the usual model and voice of its kind. What is said is kept nowhere.
ALTER TABLE voice_settings
    ADD COLUMN talk_provider_id uuid REFERENCES model_providers(id) ON DELETE SET NULL,
    ADD COLUMN talk_model text CHECK (char_length(talk_model) BETWEEN 1 AND 200),
    ADD COLUMN talk_voice text CHECK (char_length(talk_voice) BETWEEN 1 AND 200);
