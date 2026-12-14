# ADR-0053: Skill folders — references and scripts (amends ADR-0019)

Status: Accepted · Date: 2026-12-14

## Context
ADR-0019 made a skill one `SKILL.md`: a front matter and Markdown steps. The skills people share
today follow the folder format published at agentskills.io: a folder named after the skill, with
`SKILL.md` and optional `references/` (longer documents the procedure points to, read only when
needed), `scripts/` (small programs the procedure runs) and `assets/` (templates and other files).
A folder skill imported into Bragnan lost everything but its `SKILL.md`, and the steps that say
"see references/api.md" or "run scripts/report.py" could not be followed.

A script is code from elsewhere. Bragnan already runs code: in the code sandbox (ADR-0025), a
fresh container without network and without the person's files, secrets or the host. That is the
only place a skill's script may run.

## Decision
- **A skill may carry files**: `references/<path>` (text the agent can read) and `scripts/<path>`
  (programs it can ask to run). They are stored with the skill (`skill_files`, row-level security
  like `skills`), as UTF-8 text, and deleted with it. Caps: 16 files, 128 KB per file, 1 MB per
  skill (`SKILL.md` included); paths of at most 90 characters made of letters, digits, `.`, `-`,
  `_` and `/`, without `..`. Files that look like a secret are refused, as instructions are.
- **Import and export as a folder.** `POST /api/v1/skills/import` accepts a zip archive as well as
  a single `SKILL.md` (unchanged). The archive holds `SKILL.md` at its root or in a single top
  folder. `references/` and `scripts/` files are kept; anything else (`assets/`, binary files,
  other folders) is skipped and listed in the skill's provenance (`origin.skipped`), so the person
  sees what was left out. An archive is at most 1 MB and its entries are read with the caps
  above, so an archive that unpacks to more is refused. Export gives a `SKILL.md` for a skill
  without files (unchanged) and a zip folder (`<name>/SKILL.md`, `<name>/references/…`,
  `<name>/scripts/…`) otherwise. **Imported skills still start in `review`**, and the review shows
  every file, scripts in full, before the person approves.
- **Reading references**: `use_skill` lists the skill's files with their sizes and reads one with
  `file: "references/…"`; its text comes back as part of the procedure the person approved. Only
  active skills are read, as before.
- **Running scripts**: `run_skill_script` (`skill`, `script`, `args`, optional text `files`) runs
  a script of an active skill in the code sandbox, without network, exactly like `run_code`: the
  container receives the skill's files under `in/skill/` and the call's files under `in/`, the
  arguments as a JSON file, and returns its output framed as data. The language comes from the
  extension (`.py` Python, `.js`/`.mjs`/`.cjs` Node.js, `.sh` Bash); anything else is refused. The
  tool is **critical**: every run is asked, the approval cannot be remembered and helpers cannot
  run scripts. It exists only where the code sandbox is set up.
- **A skill still never grants a permission.** Its scripts gain no network, no files, no secrets
  and no tool; every tool call they inspire goes through the person's policies (ADR-0009).
- The agent's own proposals (`save_skill`) stay text only.

## Consequences
- Skills from the common folder format work in Bragnan, with their references and scripts.
- A script that needs the internet or a package that is not in the sandbox image fails in the
  sandbox; the person sees the failure, nothing else is tried.
- Assets (images, templates in binary formats) are not kept. Text templates can be shipped under
  `references/`.
