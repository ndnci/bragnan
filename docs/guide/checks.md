# Your own checks

A check is a few lines of JavaScript that run just before an action of your assistant, or just after it. It can have the assistant ask you, refuse the
action, or change what it brought back. Use one for a rule that [Permissions](features.md) does not have:

- emails only to the addresses of your company;
- nothing leaves between 22:00 and 07:00;
- the name of a project stays here;
- card numbers are hidden in what the assistant reads.

A check can only hold the assistant back. What your rules refuse stays refused, and what they ask is still asked.

## Turn them on

They are off by default. An administrator turns on **Your own checks** in **Administration → Features**, or sets `BRAGNAN_FEATURE_OWN_CHECKS=on`.

## Add one

1. Open **My Bragnan → Permissions**, and go to **Your own checks**.
2. Choose a ready check, or an empty program.
3. Change the program, for example the list of your addresses.
4. Press **Try**. The program runs on an action that is only imagined.
5. Press **Save**. It counts from the next action on.

You do not write programs? Press **Ask Bragnan to write one**, say what you want, then paste the program it gives you. The assistant cannot add, change or
remove a check by itself.

Administrators write those of everyone in **Administration → Instance**. They run before those of each person. Everyone sees their names and the actions
they look at, not their program.

## Write a program

A program has a function `before`, a function `after`, or both.

```js
const OURS = ["example.org"];

function before(action) {
  const other = action.args.to.find((address) => !OURS.includes(address.split("@").pop()));
  if (other) return refuse(other);
}
```

| `before(action)` gives back | What happens |
|---|---|
| nothing | The action goes on, if your other rules let it |
| `ask("why")` | You are asked, with the name of the check and your words |
| `refuse("why")` | The action is not done, and the assistant is told why |

```js
function after(action, result) {
  return result.replace(/\d{12,}/g, "[…]");
}
```

`after` gives back the text the assistant gets in place of `result`, or nothing to leave it as it is. It does not see files nor pictures.

`action` holds:

| Field | What it is |
|---|---|
| `tool` | The action, such as `mail_send`. **Permissions** finds them by these names too |
| `title` | Its name in English |
| `args` | What the assistant gave it. The details of a request show an example |
| `effect` | `read`, `write` (on Bragnan) or `external` (something leaves) |
| `by_itself` | `true` when nobody asked for it just now: an automation, a goal, a task done alone |
| `now` | `date` (`2026-12-26`), `time` (`08:30`) and `weekday` (1 is Monday), where you live |

A program has no network, no file and no memory of the time before. It has two seconds. `console.log` shows its words when you press **Try**.

## When one does not work

Its card says so. Until you correct it or turn it off, the actions it looks at wait for your answer, and a result it should have read is not given to the assistant.

## In a terminal

```sh
bragnan checks                                         # yours, and those of everyone
bragnan checks try ours.js --action mail_send --args '{"to":["ana@example.com"]}'
bragnan checks add "Only our addresses" ours.js --action mail_send
bragnan checks off "Only our addresses"
```

`show`, `change`, `on` and `remove` do the rest. Administrators add `--everyone`.

## What they do not cover

What you do by hand on a screen, or with a button of an app, does not go through them. Another program connected to Bragnan by
[MCP](../operations/mcp.md) does: a check that asks refuses there, since nobody can answer.

Design: [ADR-0212](../architecture/adr/0212-own-checks.md).
