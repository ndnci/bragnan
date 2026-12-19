-- Twenty-two languages: what people may choose, and how their memories are searched.

ALTER TABLE users DROP CONSTRAINT users_locale_check;
ALTER TABLE users ADD CONSTRAINT users_locale_check CHECK (locale IN (
    'en', 'fr', 'es', 'it', 'de', 'nl', 'pt', 'sv', 'da', 'nb', 'fi', 'zh', 'ja', 'ko', 'ar', 'hi',
    'az', 'hy', 'ka', 'tr', 'ru', 'uk'
));

-- PostgreSQL has stemmers for these; the other languages keep exact words. What is already stored
-- keeps the configuration saved with it: these languages could not be chosen before.
CREATE OR REPLACE FUNCTION memory_ts_config(locale text) RETURNS regconfig LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE split_part(lower(coalesce(locale, '')), '-', 1)
        WHEN 'en' THEN 'english'::regconfig
        WHEN 'fr' THEN 'french'::regconfig
        WHEN 'it' THEN 'italian'::regconfig
        WHEN 'es' THEN 'spanish'::regconfig
        WHEN 'de' THEN 'german'::regconfig
        WHEN 'pt' THEN 'portuguese'::regconfig
        WHEN 'nl' THEN 'dutch'::regconfig
        WHEN 'sv' THEN 'swedish'::regconfig
        WHEN 'da' THEN 'danish'::regconfig
        WHEN 'nb' THEN 'norwegian'::regconfig
        WHEN 'fi' THEN 'finnish'::regconfig
        WHEN 'ar' THEN 'arabic'::regconfig
        WHEN 'hi' THEN 'hindi'::regconfig
        WHEN 'hy' THEN 'armenian'::regconfig
        WHEN 'tr' THEN 'turkish'::regconfig
        WHEN 'ru' THEN 'russian'::regconfig
        ELSE 'simple'::regconfig
    END
$$;
