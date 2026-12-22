# Training a model

**My Bragnan → Training** makes a small model from one of your tables, to foresee one of its columns: which
customers leave, what a flat rents for, how long a repair takes. It runs on your server; your table goes
nowhere else.

It is not a language model, and it does not change your assistant: it is a small file that answers one question.
To give a small language model one task, see [Teach a small model a task](#teach-a-small-model-a-task).

## Before you start

- The [workshop](workshop.md) must be on, with the **Machine learning** [kit](../operations/kits.md). When one is
  missing, the screen says so, and asks your administrators for it.
- Your table is a **CSV file in Files**, with the names of the columns in its first row. A spreadsheet can be
  saved as CSV. Commas, semicolons and tabs all work, and so do numbers with a decimal comma.
- A few hundred rows are a good start. With fewer, the measures are rough, and the report says so.

## Train one

1. Choose the table, then **what to foresee**: one of its columns.
2. Say whether the answer is **one of a few values** (yes or no, a kind) or **a number**.
3. If the rows have a date and you want to foresee what comes later, give that column. The model then learns from
   the oldest rows and is judged on the latest.
4. **Leave out what you would not know yet** at the moment of asking. The date a customer left tells that they left:
   with it, the model looks perfect and is useless.

It takes a few minutes, one model at a time. You can close the page: a notification tells you when it is finished.

Or ask your assistant: *“Train a model on customers.csv to foresee who will leave.”*

## Read its report

Bragnan puts a fifth of the rows aside before anything else. The model never sees them, and is measured on them
once, at the end. The report starts with the only question that matters: **does it do better than a guess?** The guess
always gives the usual answer. When nine customers out of ten stay, saying “they stay” is right nine times out of
ten, and worth nothing.

| It says | What to do |
|---|---|
| Better than a guess | You can use it, within the error it shows. |
| Not sure | Do not rely on it. More rows may settle it. |
| No better than a guess | The table does not hold what it takes. Other columns might. |

It also shows where the model is wrong, what it relies on, what was left out of the table and why, and warns
when the result is too good to be true. **What counts most is not a cause**: if the size of a flat counts for the
rent, that says nothing of what happens when you change something.

## Use it

On its page, type what you know and ask, or choose a whole table: a copy with the answers, and for values how sure
the model is, is saved in Files. Your assistant can do both.

The model is an **ONNX** file in your Files, which other programs open too. Each of its inputs is described in the
file, under the key `bragnan`. Deleting a training deletes its report, not that file.

## What it does not do

- It does not know why. A model finds what usually goes together, and that may stop being true.
- **It must not decide about people alone.** A model trained on past decisions repeats their injustices. For hiring,
  credit, housing or health, someone must decide, and the law may ask for more.
- Pictures, long texts and several values for each date are not covered. Your assistant can write a program for
  those in the workshop.

## Teach a small model a task

A large model knows everything and costs accordingly. When the same task comes back thousands of times, a small
one can learn just that: answer in your tone, sort messages, turn notes into a fixed format.

**Try a skill first.** It is free, immediate, and you can read it. Teach a small model when the task is frequent,
always done the same way, and the large model already does it well.

1. **Say the task**, in **My Bragnan → Training → Small models taught a task**, as you would to a person. Your main
   model writes the examples, which counts in your usage.
2. **Read them.** The small model copies everything: the tone, the length, the mistakes. Correct them, leave out the
   bad ones, add your own real cases. Ten are needed; about fifty show a tone or a format.
3. **Choose where it is trained**, and the most it may cost. Before you confirm, nothing has left your server.
4. **Use it** with the instructions its page gives: it learned with those words.

Your assistant can do the first step: *“Teach a small model to answer my customers.”* It never sends anything:
only you do, on the page of the model.

### What to know before you send

- **The examples leave this server** when the service is Together AI, in the United States. Put no real name,
  address or number in them.
- The terms of some models forbid training another model with what they write. The page names the model that wrote
  your examples: read its terms before you share or sell the result.
- The service announces its price first. Nothing starts above your limit, or above the monthly limit of your
  administrators.
- **A trained model is not free to run.** At Together AI it needs a dedicated endpoint, billed by the minute while
  it runs. A LocalAI of your administrators serves it by itself.
- No service is set up at first: see [Training services](../operations/training.md). Without one, the examples can
  still be downloaded as JSONL, which other tools read.

This part was built from the documentation of these services and tried against a stand-in: it is **not confirmed on
a real account yet**. Tell us how it goes.

## Have a robot learn

**My Bragnan → Training → Robots in a simulation** shows what learning by trying is. A simulated robot changes a
little how it moves, keeps what goes further, and starts again thousands of times, on your server's processors.

It needs the [workshop](workshop.md) and the **Physics and robots** [kit](../operations/kits.md).

| It learns to | How hard | Time that is usually enough |
|---|---|---|
| Balance a pole | Easy | 5 minutes |
| Swim, with three links | Easy | 5 minutes |
| Run on two legs | Medium | 15 minutes |
| Hop on one leg | Hard | 15 minutes |
| Walk on two legs | Hard | 15 minutes |

This is with four processors. With fewer, or for a robot that goes further and falls less, give it 45 minutes.

Watch the curve while it learns, or leave: a notification tells you when it is finished. Its page then has:

- **an ordinary try to play back** in 3D, neither the best nor the worst;
- **what it is worth**, in twenty tries it never made, beside the same robot doing nothing;
- **whether it holds in slightly different worlds**, with other masses, friction and joints. A robot that fails there
  learned one world by heart. Training it **in worlds that differ a little** takes longer and holds better;
- **what it learned**, a table of numbers to download, with how to use it.

Or ask your assistant: *“Teach a robot to swim, and show me.”*

**A robot that works in a simulation may not work outside of it.** Real motors are slower, real floors are not flat, and
nothing weighs exactly what was written. Bragnan drives no real robot: this is for discovering and for teaching. For
another machine or another world, your assistant can write the program in the workshop.

In a terminal: `bragnan api GET /trainings`, `bragnan api GET /teachings` and `bragnan api GET /robots`. Design:
[ADR-0114](../architecture/adr/0114-training-models.md).
