# Traces for a tracking tool

Bragnan can tell a tool of yours what each request did: how long each step took, which tool and which model, tokens, cost, and how it ended.
It is off until an administrator sets it up. Design: [ADR-0207](../architecture/adr/0207-traces-for-a-tracking-tool.md).

To know what people spend, [Statistics](statistics.md) is enough and needs nothing else. This is for those who already follow other assistants in such a tool, or who want to
see over time which model or which tool is slow.

## What is sent, and what is not

| Sent | Never sent |
|---|---|
| When a request and each of its steps began and ended | Messages, answers, titles, summaries |
| Names of tools and models, the kind of service of the model | Addresses of pages, names of files, email addresses |
| Tokens: read, written, read from the cache, of reasoning | What a tool was asked and what it gave |
| The cost, when the price of the model is known | The text of an error (its code is sent) |
| Numbers for the person, the conversation and the request, that mean nothing outside of this instance | Anything of a private conversation, not even that there was one |

There is no option to send the words. The name of a tool can be one you chose, when it comes from an MCP server or an API you connected.

## Set it up

**Administration → Connected services → Traces for a tracking tool**. It asks for your password. In a terminal: `bragnan admin set traces`.

### Langfuse

In the cloud or on a server of yours, version 3.22 or later.

1. In the settings of your project, copy the **project ID**.
2. Under **API keys**, make a key and copy the **secret key**, which starts with `sk-lf-`. The public key is not needed.
3. In Bragnan, choose **Langfuse**, and give the address (`https://cloud.langfuse.com` in Europe, `https://us.cloud.langfuse.com` in the United States, or yours), the project ID and
   the secret key.

Each request is a trace, with a session for each conversation. Requests that helped another one are inside of its trace.

### Any tool that takes OpenTelemetry

Choose **Another tool, by OpenTelemetry**. The tool must take **OTLP over HTTP, in JSON**: most do, directly or through the
[OpenTelemetry Collector](https://opentelemetry.io/docs/collector/).

- **Address**: `/v1/traces` is added when it is not there. For a collector beside Bragnan: `http://collector:4318`.
- **Name and value of the header**: what the tool asks for, for example `Authorization` and `Bearer …`. Both empty for a collector that asks for nothing.

The names follow the conventions of OpenTelemetry for models (`gen_ai.*`): `invoke_agent bragnan` for a request, `chat <model>` for a call to a model, `execute_tool <tool>` for a tool.

To look at it on your own computer, [Jaeger](https://www.jaegertracing.io/) starts with one command and needs no key:

```sh
docker run --rm -p 16686:16686 -p 4318:4318 jaegertracing/jaeger:latest
```

## When the tool does not answer

Requests go on as usual: traces are sent afterwards, by the worker, a few seconds after a request ended. If the tool is away, Bragnan tries again less and less often for about three days, then stops.
If it refuses the key, Bragnan stops at once. **Health → Given up for now** says why, with a button to try again. Changing the setting tries again too.

What ended more than a day ago is not sent.

## In the environment

| Variable | |
|---|---|
| `BRAGNAN_TRACES` | `off` (by default), `langfuse` or `otlp` |
| `BRAGNAN_TRACES_URL` | The address of the tool |
| `BRAGNAN_TRACES_LANGFUSE_PROJECT`, `BRAGNAN_TRACES_LANGFUSE_KEY_FILE` | For Langfuse: the project ID, and the file that holds the secret key |
| `BRAGNAN_TRACES_HEADER`, `BRAGNAN_TRACES_HEADER_VALUE_FILE` | For another tool: the name of its header, and the file that holds its value |
