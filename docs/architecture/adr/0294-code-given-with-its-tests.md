# ADR-0294: Code is given with its tests

Status: Accepted · Date: 2026-12-31 · Completes [ADR-0066](0066-automation-programs.md), [ADR-0046](0046-javascript-apps.md)

## Context
The assistant writes code that stays: programs of automations, apps, scripts in the workshop, changes in a repository. It tried a program once before the person approved it, on what the
sites answered that day. What had not happened that day was never tried: nothing new, the first run, an empty answer, an error of the service. These are the cases in which programs failed later, at night,
and had to be repaired. An app was tested only as much as the assistant thought of it.

## What was measured
Nine requests for a program (a table, a file, an API, dates, money), written three times each by DeepSeek V4.1 Flash with the answer lengths Bragnan allows, run in the sandbox and judged on 59
cases that the model never saw.

| | Right in every case | Never written | Text written | Time |
|---|---|---|---|---|
| No tests | 24 of 27 | 0 | 8 400 tokens | 50 s |
| Tests required with the program, in one call | 18 of 27 | 9 | 20 400 tokens | 89 s |
| The program first, then its tests | 27 of 27 | 0 | 17 000 tokens | 84 s |

Asked for both at once, the model thought about both until its answer was cut, and gave neither. The programs that were wrong without tests worked on the day they were written: one of them would
never have said anything, on any day. It is a small sample, with one model: it shows the direction, not a rate.

## Decision
- **The code first.** The program of an automation is written and tried as before. Once it works, the answer of the tool asks for its tests, with how its language writes them: at most eight short ones,
  written from the request and not from the program, on what is easy to get wrong.
- **They are a second file, kept with the version**, for the test library that comes with the language (`unittest` or plain functions, `node:test`): nothing to install. They call the functions of the program,
  which starts its work only when it is run itself. The next versions keep them.
- **They run where the program runs**, with no site, an empty state and nothing of the person's. Bragnan answers nothing there: a test gives its own answers. So nobody is asked before they run, while
  the try of the program itself still asks.
- **A test may be the one that is wrong.** The program is tried whatever its tests say, the card shows both, and the person decides. A version that needs no answer (ADR-0187) runs only when both passed.
- **An app is refused while a tool of its has no test**, when it is built: its files are written by then.
- **Elsewhere it is asked**: in the workshop, a repository or a computer, the assistant is told to write tests once the code works, with the project's own tool, to correct the code three times at most, and to
  say what still fails. Nothing there can prove that it did.
- **It is told only when it may write code**: while a tool that writes some is offered. A request about anything else pays nothing for it. A calculation that is thrown away has no tests.
- **Not in a fast request** ([ADR-0286](0286-fast-mode.md)): who asked for speed gets the program at once. Its next version is asked for its tests.
- **On by default, with two switches**: the feature `tested_code` for the instance, and one for each person. Off, nothing is asked nor refused; the tests that a version has still run.

## Alternatives considered
- **Refusing a program without tests, or writing the tests before the code.** Rejected: measured above for the first; the second asks for even more before anything exists.
- **No tests.** Rejected as the default: what fails later fails without a word, at night. It is one switch away for who prefers speed.
- **A tool of its own for the tests.** Rejected: one more tool to explain, for what is one more argument of the one that tests.
- **A test framework of our own, or the most used one of each language.** Rejected: the sandbox has the standard library only, and a program may stay for years.
- **A part of the code that must be covered.** Rejected: a number that is easy to reach with tests that check nothing.

## Consequences
- `automation_scripts.tests` holds the file; the last test of a version says how many ran and which failed. The person reads both on the card before approving.
- Writing a program takes about twice the text, and 1.7 times as long.
- A repair that Bragnan writes by itself (ADR-0194) keeps the tests of the version it corrects.
- Versions written before have no tests, and go on running. Their next version is asked for some.
