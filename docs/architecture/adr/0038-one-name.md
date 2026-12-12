# ADR-0038: One assistant, one name: Bragnan

Status: Accepted · Date: 2026-12-12

## Context
Each person named their agent at setup ("Name your agent") and could rename it in Settings or by
asking it (`rename_agent`). The interface then said "your agent" everywhere.

That made people stop on a question that does not matter to them, at the very first screen. It
also made Bragnan look like a collection of agents to manage, when it is one assistant that
works for you: it already hands parts of a task to helpers (`delegate`) and picks the model for
each step, without asking you to choose who does what. A name chosen per person also made the
documentation, support and an instance shared by a family harder to follow: "ask Nova" means
nothing to someone else.

## Decision
- The assistant is called **Bragnan**, for everyone, in every language. There is no setting, no
  API field and no tool to change it.
- The `agents.name` column is dropped. `agent_name` leaves the setup, invitation and profile
  requests, `AgentDto.name` leaves `GET /api/v1/me`, `bragnan admin create` loses
  `--agent-name`, and the `rename_agent` tool is removed. The system prompt says "You are
  Bragnan".
- The interface says "Bragnan" where it said "your agent". Where an action of someone else's
  assistant is shown (a shared task, a shared vault item), it reads "Bragnan (for Ada)".
- Settings → Agent becomes Settings → Bragnan, with the guide, the setup assistant and the
  browser settings. The setup assistant loses its agent step.
- Internally the agent stays a row per person (`agents`): runs, budgets, the kill switch and
  statistics hang off it. Helpers stay an implementation detail, visible in Activity.
- Tests that needed a sensitive write now use `delete_task`.

## Consequences
- The first screen asks only for what matters: email, passphrase, name, language.
- Clients sending `agent_name` keep working: the field is ignored. Clients reading
  `agent.name` from `/api/v1/me` must show "Bragnan" instead.
- Usage statistics grouped by agent are labelled with the person the agent works for.
- People who liked naming their assistant lose that; the brand and the documentation gain one
  word for one thing.
