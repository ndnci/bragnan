# Skills

A skill is a procedure Bragnan follows when it fits your request: "my Friday review", "how I file a
receipt", "make the monthly report from this CSV". Fifty-nine come with Bragnan. You write others
once, or Bragnan proposes one, or you install one somebody shared. Skills have their own place in the
menu: **Skills**.

A skill never gives Bragnan more permissions. Every action it leads to still goes through your
rules and approvals (My Bragnan → Permissions).

## The ones that come with Bragnan

Sorting the inbox, preparing a meeting, planning the meals or a trip, reading a contract, reviewing
code: they are there from the start, by category, and Bragnan follows the one that fits. You do not
have to name it.

They stay up to date with Bragnan, and they are yours to change:

- **Change one** and updates leave it as it is. When Bragnan has a newer version, the screen says so:
  **Use the new version** replaces yours, and **Put the original back** undoes your changes.
- **Turn one off or delete it** and it stays so. Deleted ones are listed at the bottom of the screen,
  each with **Put back**.

Their steps are written in English, which models follow best; Bragnan still answers in your language.

## The catalog

**Catalog**, at the top of the screen, has the skills other people shared. Search by words or
category, and open one to read all its steps before installing it. Once installed, it waits among your
skills: Bragnan uses it only after you **approve** it. An update waits for your approval too.

To **share one of yours**, open it and press **Publish…**: a title, one to three categories, a license
chosen among all those that exist (each says what it allows), and the name to show as its author. The
catalog's reviewers read it, and you are told their decision.
Bragnan refuses to send a skill that holds what looks like a password or a key, or one that somebody
else wrote. Your administrators decide who may publish
(Administration → Apps).

You can also ask: "is there a skill to prepare a job interview?", "publish my weekly review".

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

Design: [ADR-0019](../architecture/adr/0019-skills.md),
[ADR-0053](../architecture/adr/0053-skill-folders.md) and
[ADR-0088](../architecture/adr/0088-skills-catalog.md).
