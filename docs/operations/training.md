# Training services

People can teach a small language model one task
([guide](../guide/training.md#teach-a-small-model-a-task)). Bragnan has the examples written and read; the training
itself needs graphics cards, so another service does it. None is set up at first, and the screen says so.

Set one up in **Administration → Connected services**, or with the variables below. Who may use it: the people whose
role may use models of their own.

::: warning Not confirmed on a real account yet
Both were built from their documentation and tried against a stand-in. Start with one small training, and look at
your account there.
:::

## Together AI

A company in the United States: the kept examples and the task are sent there, and nothing else.

1. On [together.ai](https://api.together.ai/settings/api-keys), create an account, add credit and create an API key.
2. Give the key in **Connected services → Together AI, to train small models**, with the most everyone's trainings
   may cost together over thirty days (50 dollars unless you change it).

| Variable | What it is |
|---|---|
| `BRAGNAN_TOGETHER_API_KEY_FILE` (or `BRAGNAN_TOGETHER_API_KEY`) | The key |
| `BRAGNAN_TOGETHER_MONTHLY_USD` | The most for everyone over thirty days, in US dollars: 50 |

**What is spent.** Each person gives a limit for each training. Together AI announces a price before it starts;
Bragnan starts nothing above that limit, nor when the prices announced over thirty days would go over yours.
Deleting a training does not give its price back. These are announced prices: your invoice is at Together AI, and a
spending limit on your account there is a good idea.

**The model stays there.** To use it, start a dedicated endpoint for it on Together AI, billed by the minute while it
runs, then add that endpoint in **Administration → Models**. Stop it when nobody needs it.

## A LocalAI of yours

Nothing leaves your network and nothing is billed, but it needs a computer with a graphics card.

**The LocalAI that Bragnan installs cannot do it.** Training needs LocalAI's add-ons, which download and run
programs: they stay off in Bragnan's own install. Use another LocalAI, on another computer:

1. Run [LocalAI](https://localai.io) with its add-ons on, and install the training one, `trl`.
2. Keep it on your own network: whoever reaches its address can have it run programs. Give it a key.
3. Give its address in **Connected services → A LocalAI that trains small models**. An address of your own network
   works, because only an administrator can give it.

| Variable | What it is |
|---|---|
| `BRAGNAN_TUNING_LOCALAI_URL` | Its address, for example `http://gpu.home:8080` |
| `BRAGNAN_TUNING_LOCALAI_KEY_FILE` (or `BRAGNAN_TUNING_LOCALAI_KEY`) | Its key, when it has one |

It serves what it trained: add that LocalAI in **Administration → Models**, and the model is there under its name.

## When it goes wrong

The page of each model says why it stopped, in words, with what the service answered. Two cases ask for a look at
your account there before trying again: the service stopped answering while a training was under way, and a stop it
did not confirm. In both, the training may go on and be billed.
