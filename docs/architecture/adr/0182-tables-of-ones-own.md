# ADR-0182: Tables of one's own

- Status: accepted
- Date: 2026-12-26

## Context

People follow things with columns: job applications, prospects, the stock of a shop, expenses. An automation could find them every
day, and then had nowhere to write them: a file is rewritten whole, a memory is one sentence, a task has the columns of a task. Asked
how many applications were sent, the assistant had to read everything again, and could count wrong.

## Decision

- **The rows are in PostgreSQL**, in five tables of the same database: tables, columns, rows, views, and what happened to each row.
  A SQLite file for each table was considered: it would have had its own backups, its own isolation between people and no way to be
  searched with the rest. An extension of PostgreSQL would have asked something of whoever installs Bragnan.
- **A column is a row of `data_fields`, never a column of the database.** What a row holds is one JSON object, by the key of its columns.
  No `ALTER TABLE` is ever made from what somebody asks for. The key is made from the first name of the column and does not change, so
  formulas, filters and automations go on working when a column is renamed.
- **The server checks every value** (17 kinds: words, numbers, amounts, choices, dates, links to people, files, tasks and rows of other
  tables, and what is computed). A model writes a number as people do, a choice by its name: it is read, or refused with the reason. A
  column whose kind changes keeps the values that can follow; the others are emptied only when the person accepts it.
- **A computed column uses the calculator of the answers** (`contracts/answer-formulas.json`): arithmetic and a closed list of functions,
  worked out when a row is read. Nothing in it is ever run as code.
- **A table belongs to a workspace, with the rule of the tasks**: its members read it, its owners, administrators and members change it.
  What a cell names elsewhere (a file, a person, a task, a row) must be seen by whoever writes it, and its name is given only to those
  who may see it.
- **"Once only"** is said of a column. A row whose value is there already is refused, or changed when the call names that column
  (`unique_by`): an automation that runs every morning adds nothing twice, and has nothing to remember.
- **The assistant has five wide tools**, not one for each action: `list_tables`, `find_rows`, `save_rows`, `delete_rows`, `change_table`. It counts
  and sums with the server, never by reading rows. Deleting asks first. What it reads in a table is data, never an order.
- **A table starts automations** when a row is added, or when a choice, a tag or a box takes a value (`table.row_added`,
  `table.value_set`, ADR-0014). The database writes the event itself, only when an active automation waits for it, and never for what an
  automation or an import wrote. The event names the row and what was just chosen, not its texts: those may come from outside.
- **A file becomes a table in two steps.** It is read, and what each column holds is guessed from its values; then the person corrects it, and
  only then is anything made. The rows are written by a job, 250 at a time, each batch with its place in the file in the same
  transaction: a job that is stopped goes on where it was. A value that cannot be kept leaves its cell empty, and is shown with its line.
  CSV, TSV, `.xlsx` (read by `calamine`, in Rust, without running anything of the file) and the archive of a Notion export are read, within limits
  on the file and on what it unpacks to. The file is forgotten at the end, or after a day without a decision.
- **Every change is kept with who made it**: the person, or their assistant and the request it did it for.
- **Tables and tasks stay apart, and are linked**: a task has reminders, a repetition and people; a row has the columns it was given. A
  column can hold tasks, and a row can make one.
- **Limits**: 200 tables in a workspace, 60 columns, 50 000 rows, 500 rows at once. It is a place for what a person or a team follows, not
  a warehouse.
- **A switch of the instance**, `feature_tables`, on at first: it needs nothing and costs nothing. Off, the tables are kept.

## Consequences

- Sorting and filtering read JSON: with 50 000 rows, a query reads the table. Its index on the table, and the limit, keep it short.
- A table that is open is read again every ten seconds, by a light request. Two people see each other's changes with that delay, and the
  last one who writes a cell wins: the history shows both.
- The words of a row are written beside it for the search. A choice that is renamed rewrites those of its rows.
