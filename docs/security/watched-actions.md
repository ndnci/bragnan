# Watched actions

Bragnan's assistant reads pages, emails and files written by others, and then acts. Its [rules](../guide/autonomy.md) say what asks you
first. Three protections watch what the rules let through. Design: [ADR-0195](../architecture/adr/0195-second-opinion.md) and
[ADR-0196](../architecture/adr/0196-traps.md).

## A second opinion

Before a weighty action that nobody is asked about, such as an email where the assistant acts freely, a short request to your model
compares the action with what you asked. When it does not fit, the assistant asks you, and the card says why.

- It only makes the assistant ask **more**, never less. Without a clear yes, you are asked.
- The request holds your message, up to eight others of yours in the same conversation, and the action, without passwords or keys. It has no tool.
- Doubts that are not useful can stop. The arrow of **Allow** says that this action needs no second look, until this request ends, for an hour, or always. You can take
  it back in Permissions. It allows nothing else: the other protections below still ask.
- It counts in the budget of the request, and the action comes a few seconds later.

Choose where in **My Bragnan → Permissions**, or with `bragnan settings set second-opinion` in a [terminal](../guide/terminal.md):

| Choice | What is looked at |
|---|---|
| `free` (default) | Actions where an administrator lets the assistant act without asking |
| `always` | Also the actions you allowed for good |
| `never` | Nothing |

The assistant cannot change this choice from a conversation.

## Traps

Some texts hold orders for an assistant in characters that nobody sees. Bragnan takes these characters out of the pages, emails and files it
reads, and out of what a connected service says of its tools.

When they spelled words, the text is a trap. The step says so in the details of the request, and from then on **everything that
leaves the request waits for you**, whatever you had allowed.

## Secrets on their way out

An action that would send one of these always asks you, whatever you had allowed:

- a private key;
- the key or the token of a well-known service (GitHub, GitLab, Slack, Stripe, AWS, Google, OpenAI, Anthropic, Hugging Face, npm, Bragnan…);
- the number of a payment card.

A password, or a key whose form is not known, is not recognised. Keep them in the [vault](../guide/features.md#the-vault): the assistant uses them there without seeing them.

## Texts read twice

An administrator can have each text from outside read once more by the model, which says whether it gives orders to an assistant. It finds traps
written in plain words, and it can be wrong. It is off by default: each page, email or file costs one more short request.

## Rules of your own

For a rule that none of these has, such as emails only to some addresses, write a [check](../guide/checks.md).

## Turning them on and off

In **Administration → Features**, or with these variables:

| Protection | Variable | Default |
|---|---|---|
| A second opinion | `BRAGNAN_FEATURE_SECOND_OPINION` | `on` |
| Traps and secrets | `BRAGNAN_FEATURE_TRAPS` | `on` |
| Texts read twice for traps | `BRAGNAN_FEATURE_TRAP_READER` | `off` |
