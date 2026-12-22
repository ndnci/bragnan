# ADR-0114: Training models of one's own

Status: Accepted · Date: 2026-12-22 · Builds on [ADR-0090](0090-workshop.md),
[ADR-0100](0100-science-kits.md), [ADR-0087](0087-models-on-this-server.md)

## Context
People have tables that hold an answer: which customers leave, what a flat rents for, which machine will
stop. The workshop and the machine learning kit let the assistant write a program for it each time, with no
guarantee that the test is fair, no trace of what was measured, and a result that only that program can
open. Two other wishes come with it: a small model that writes like a larger one for one precise task, and
a robot that learns in a simulation.

These are three different things. They share a screen, a history and a rule: **say honestly what the result
is worth**.

## Decision

### One place, Training
A training has a goal, its data, a state, what was measured and its result. It belongs to one person. The screen
**Training** creates one step by step, follows it, and shows its report; the assistant has tools for the same,
and the terminal reaches it like the rest (ADR-0111, ADR-0113).

### Level 1: foresee a column of a table
- **A program of Bragnan, not of the model**, does the work (`kits/training/table.py`): it always splits the
  data first, compares a linear model, a random forest and gradient boosting, and measures the best one once, on
  a fifth of the rows it never saw. With a column of dates, those are the last rows. The assistant chooses the
  question; it cannot choose how it is judged.
- **The comparison is with a guess**, not with zero: the usual value, or the middle one. The report says whether
  the model does better, does not, or whether nobody can tell with so few rows.
- **It warns** when there are few rows, when rare values were left out, and when a column seems to give the answer
  away.
- **It runs in a workshop of its own**, named by the training, with the machine learning kit and without network
  (gVisor, ADR-0036). The person's own workshop is neither seen nor changed.
- **It goes step by step**, each under the five minutes a command may take, and keeps where it is: a server that
  restarts goes on, and a method that is too slow is left out and said.

### The result is a file of numbers
The model is an **ONNX** file in the person's Files, with what each input is inside it. Python's own format (pickle)
runs code when it is opened and is never used for a result. Another program can use the file; deleting,
versions, quotas and sharing are those of any file. Using it opens the same kind of workshop: a file someone
else made is never opened by the server itself.

### Level 2: a small model for one task
- A larger model writes examples from the person's instructions; the person reads them before anything
  is sent anywhere. Which model taught is kept with the result, with a warning: its terms may forbid
  training another model with what it writes.
- **The training is done by a service behind one interface**, set up by an administrator: Together AI, outside, with
  its price asked first; or a LocalAI of the administrator's, with a graphics card. Two settings, each with its own
  address and key, so that a key never goes to the other.
- **Not the LocalAI Bragnan installs** (ADR-0087). LocalAI trains with an add-on it downloads and runs, and Bragnan
  keeps add-ons off there. Turning them on for everyone, for what few servers can do, is not worth it.
- **Two limits of money**: the one the person gives for this training, and one for the whole server over thirty days,
  in a table that deletions do not touch. Nothing starts without a price under both.
- **A start that got no answer is not tried again.** The service's own list is searched for it first; when it is not
  there, the person is told to look at the account. Paying twice is worse than stopping.
- **The result stays where it was made.** Together AI serves it on an endpoint billed by the minute; the LocalAI that
  trained a model serves it. The files could be fetched from Together AI, but the models of this server do not open
  that format, and converting it needs a program Bragnan does not have.
- The assistant can have examples written. It never reads them for the person, chooses a service or sends anything.

### Level 3: a robot in a simulation
- The simulation kit (MuJoCo, Gymnasium) trains on the processor, inside the same kind of workshop, one step at a
  time, with a program of Bragnan's (`kits/training/robot.py`). Five known worlds of Gymnasium, from a pole to balance
  to two legs that walk; the assistant writes a program in the workshop for anything else.
- **Augmented random search** (Mania, Guy and Recht, 2018) and a controller that is one table of numbers. On these
  worlds, its authors find it does as well as larger methods; it uses every processor, needs no training
  library, and its result can be read.
- **It is measured beside a robot that does nothing**, in tries it never made, then in worlds with other masses,
  friction and joints: what learned one world by heart is said to have done so.
- The report has how it progressed, and an ordinary try to play back in the scene view (ADR-0112). What it learned
  is a text file of numbers, not a program.
- The screen says what this is not: a robot that works in a simulation may not work outside of it, and Bragnan
  drives no real one.

## Alternatives considered
- **The assistant writes the training program.** It still can, in the workshop, for what these levels do not cover. A
  number measured by a program that changes each time cannot be trusted by someone who cannot read it.
- **Training in the worker's own process.** Rejected: data people receive from others, and libraries this large,
  belong in the sandbox.
- **PPO with Stable-Baselines3** for level 3. It is in the kit for the assistant's own programs. For these worlds it takes
  longer on a processor, and its result is a file only the same library opens.
- **An AutoML library.** Rejected: hundreds of attempts on a small table find luck, take hours, and their
  results do not export to one open format.
- **Renting graphics cards directly.** Rejected for now: keys, images and bills of another kind, for what the
  services of level 2 already do.

## Consequences
- Training needs the workshop and a kit; when one is missing, the screen and the assistant say so and offer to
  ask an administrator (ADR-0091).
- Text, pictures and time series with several values per date are not covered by level 1; long texts are left out of
  a table, and the report says so.
- A trained model has to be added by an administrator like any other: Bragnan starts no billed endpoint.
- The services of level 2 were built from their documentation. Until someone confirms one with an account, the
  screen says so.
