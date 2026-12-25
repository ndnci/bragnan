# Bragnan in other programs

Many programs are made to talk to a model: code editors, chat apps, extensions, scripts. Those that accept an “OpenAI
compatible” service can talk to Bragnan instead. They then get your assistant, with what it remembers and its tools, rather than a
bare model.

## Turn it on

It is off at first, because it is one more way in. An administrator turns it on in **Administration → Features → Other
programs talk to Bragnan like to a model**, with `bragnan features on openai_api` in the terminal, or with
`BRAGNAN_FEATURE_OPENAI_API=on` on the server.

## Set up a program

1. Create an API token in **My Bragnan → Devices → API tokens**. It is shown once. Your role must allow API tokens.
2. In the program, choose an “OpenAI compatible” service, and give it:

   | What it asks | What to give |
   | --- | --- |
   | Address (base URL) | `https://your-bragnan.example/api/v1/openai` |
   | API key | your token, which starts with `bgk_` |
   | Model | `bragnan` |

To try it:

```bash
curl https://your-bragnan.example/api/v1/openai/chat/completions \
  -H "Authorization: Bearer $BRAGNAN_TOKEN" -H "Content-Type: application/json" \
  -d '{ "model": "bragnan", "messages": [{ "role": "user", "content": "What is on my calendar today?" }] }'
```

Add `"stream": true` to receive the answer as it is written.

## What to expect

- **It is a request like any other.** It uses the model you chose in Bragnan, counts in your limits, and is in your requests and your
  Activity. When Bragnan needs your approval, it asks in the app, and the program waits for the answer.
- **A conversation goes on.** What you write next in the same conversation of the program goes on with the same conversation in Bragnan.
- **Only text.** Pictures and files are refused: send them in the app. A chart or a table that Bragnan draws arrives as text.
- **The program's own functions are refused.** An editor that wants the model to change files by calling its functions does not work
  this way. Its chat does.
- **Temperature and the like are ignored**: Bragnan decides them.

Whoever has the token can ask your assistant anything you can. Make one token for each program, and revoke it in the same place when you stop using it.
