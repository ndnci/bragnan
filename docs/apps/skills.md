# Skills

A skill is a procedure Bragnan follows when it fits your request: "my Friday review", "how I file a
receipt", "make the monthly report from this CSV". You write it once, or Bragnan proposes one, or
you import one somebody shared. Skills have their own place in the menu: **Skills**.

A skill never gives Bragnan more permissions. Every action it leads to still goes through your
rules and approvals (My Bragnan → Permissions).

## What a skill is made of

The common skill folder format:

```text
pdf-report/
├── SKILL.md            the name, when to use it, and the steps
├── references/         optional: longer documents the steps point to
│   └── format.md
└── scripts/            optional: small programs the steps run
    └── report.py
```

`SKILL.md` starts with a front matter, then the steps in Markdown:

```markdown
---
name: pdf-report
description: Make a report from a CSV of sales
license: MIT
---

1. Read references/format.md.
2. Run scripts/report.py with the CSV the person gave.
```

- `name` is lowercase words joined by hyphens; `description` says in one sentence when the skill
  applies. `tools` (or `allowed-tools`), `author`, `url`, `license` and `version` are optional.
- **References** are text files Bragnan reads when the steps need them.
- **Scripts** are Python (`.py`), JavaScript (`.js`, `.mjs`, `.cjs`) or Bash (`.sh`) programs.
  They run only in the code sandbox, without network and without access to your files, secrets or
  the server, and **Bragnan asks you before every run**; that approval cannot be remembered.
  Scripts need the code sandbox ([Code sandbox and browser](../operations/sandbox.md)).
- Other folders (`assets/` for instance) and files that are not text are not kept: the skill's
  "Where it comes from" lists what was left out.

Limits: 16 files, 128 KB per file, 1 MB for a skill and its files, 1 MB for an imported archive.
A skill or a file that looks like it holds a password or a key is refused.

## Import and export

**Import a file** accepts a `SKILL.md`, or a skill folder as a `.zip` archive (with `SKILL.md` at
its root or in one top folder). An imported skill always waits for your review: read the steps and
open each file, scripts in full, then **Approve**. Until then Bragnan cannot read or run any of it.

**Export** gives back a `SKILL.md` for a skill without files, and a `.zip` folder otherwise.

Skills Bragnan proposes in a conversation are text only and also wait for your review. Editing a
skill counts as your review.

Design: [ADR-0019](../architecture/adr/0019-skills.md) and
[ADR-0053](../architecture/adr/0053-skill-folders.md).
