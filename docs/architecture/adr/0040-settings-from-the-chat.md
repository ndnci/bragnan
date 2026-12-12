# ADR-0040: Settings from the chat

Status: Accepted · Date: 2026-12-12

## Context
Bragnan has many settings, spread over a dozen sections. People ask the assistant "is there a
dark mode?" or "stop the notifications at night" instead of looking for the screen. Until now the
assistant could neither say whether an option exists nor change it.

Some settings must never move because a model asked: permissions and approvals, the kill switch,
sign-in, provider keys, spending limits, what administrators set for others. What the model
writes never widens its own scope (ADR-0009), and a hostile page or email (ADR-0039) must not be
able to turn protections off through a setting.

## Decision
- **One catalog** (`crates/agent/src/settings_catalog.rs`) lists the settings the chat may talk
  about: an id, the Settings section that shows it, the label's path in the web app's messages, a
  description in English for the model, and its kind (text, choice, toggle, number, time zone,
  daily hours, or **screen only**).
- **Two tools**, offered like the others when a request is about settings, and found with
  `find_tools` otherwise (always offering them would push out the tools a request names):
  - `find_settings` (read, low risk) lists the matching settings with their current value, what
    they accept and their section. With one match, the result opens that section.
  - `change_setting` (write, low risk) changes one comfort setting: name, language, theme, time
    zone, voice, notification channels, quiet hours, daily digest, browser recording. It checks
    the value, then calls the same functions as the Settings screens, with their checks. The
    result gives the old value, to undo.
- **Screen-only settings** are listed, so the assistant can say where they are, but
  `change_setting` refuses them: permissions, kill switch, two-step sign-in, passkeys, API
  tokens, sessions, models and their keys, spending limits, email accounts, chat apps, MCP
  servers, connected accounts, people. A test refuses any catalog entry whose id or section names
  a permission, a token, a password or security unless it is screen only. Administrator settings
  are not in the catalog.
- **The catalog and the web app agree**: a test checks that every section exists in
  `settingsTabs` and every label is a message of the English catalog. The Settings search already
  finds these sections through the same messages.
- When a step about a setting succeeds, the web app reloads its data, so a new theme or language
  shows without a reload.

## Consequences
- Adding a setting the chat may change means adding a catalog entry and a branch in `change`,
  with a test. Settings that are not in the catalog stay screen-only by default.
- Comfort settings change without approval, as they would in two clicks. A person who wants to
  be asked can set `change_setting` to "ask first" in Permissions.
