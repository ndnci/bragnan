# ADR-0084: Twenty-two languages, one list, and how one is added

Status: Accepted · Date: 2026-12-19

## Context
Bragnan spoke English, French, Spanish, Italian and German. The list was written in a dozen places
(the web app, the phone app, the extension, the server, the database, the installer), and the emails
of the server had their own tables inside the code. None of the five languages is read from right to
left, uses another alphabet, or has more than two plurals.

## Decision
- **Languages**: English, French, Spanish, Italian, German, Dutch, Portuguese (European), Swedish,
  Danish, Norwegian (Bokmål), Finnish, Chinese (simplified), Japanese, Korean, Arabic, Hindi,
  Azerbaijani, Armenian, Georgian, Turkish, Russian and Ukrainian.
- **One list**, in `crates/core/src/locale.rs` for the server and `packages/i18n/src/index.ts` for
  the apps. Tests compare the two, the constraint of `users.locale` and the catalogs: a language
  missing somewhere does not pass.
- **Every text is in a JSON catalog**, the emails and notifications of the server included
  (`crates/notify/messages`). A missing or extra text, or a variable that differs, fails the tests.
- **Translated by a model, corrected by people.** `make translate` fills in what is missing with
  translify and Vercel AI Gateway. Only texts of the interface are sent. What is already there is never
  written again, so corrections stay.
- **Plurals** use ICU in the apps. The server has no plural rules: where a language needs several
  forms, its text puts the number apart ("New messages: 3").
- **Right to left**: the page has `dir="rtl"` in Arabic and its classes are logical (start and end,
  never left and right). Arrows that mean a direction turn over. Code, addresses and the text people
  type keep their own direction.
- **Dates and numbers** come from the browser. Chromium has none for Azerbaijani, Armenian and
  Georgian; FormatJS brings them to those three languages alone.
- **Memory search** uses the stemmer PostgreSQL has for a language, and exact words for the others.
  The language of a memory is recognised by its alphabet first, then by its common words.

## To add a language
1. Add it to the two lists, to a new migration of `users.locale` (and of `memory_ts_config` when
   PostgreSQL has a stemmer for it) and to `host_locale` in `deploy/install/install.sh`.
2. Give it its flag (`LanguageSelect.tsx`) and its words in `crates/memory/src/lang.rs`.
3. Run `make translate`, read what it wrote, then run the tests.

## Consequences
- A new text needs its 21 translations before a pull request passes.
- Translations were read through for mistakes by the same means they were made. People who speak a
  language natively will find better words; their corrections are a change of one file.
- Chinese and Japanese do not separate words with spaces, so for them search by exact words finds
  little: search by meaning does the work.
- Local voices exist for fourteen languages only ([ADR-0031](0031-voice.md)).
- The documentation stays in English, with its two French pages.
- The Chrome Web Store has no page in Azerbaijani, Armenian or Georgian: there the name and the
  description of the extension are in English, its screens are not.
