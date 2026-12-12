# Automations

Automations are routines that run without anyone asking each time. People create them in the
Automations panel, or approve one the agent proposes. Design: ADR-0014.

## What the operator runs

The **worker** runs everything. Its `automations.tick` job runs every minute and does four things:

- queues due occurrences;
- matches task events;
- executes queued runs;
- records the outcome of the agent runs those runs started.

No extra configuration is needed. With several worker replicas, each minute still runs one tick,
and each occurrence runs once.

Things to know:

- **Downtime.** When the worker comes back, each automation applies its own catch-up policy:
  - skip the missed occurrences, and record them as `missed`;
  - run the latest missed occurrence once;
  - run every missed occurrence, up to 10.
- **Clock.** Occurrences are computed in each automation's IANA time zone. The server's own time
  zone does not matter, but its clock must be right: webhook signatures are refused when the
  sender's clock and the server's differ by more than 5 minutes.
- **Limits.**
  - At most 60 runs per automation per hour.
  - At most 200 automations per person.
  - An optional monthly budget per automation for agent runs. A person is told once a month when
    one is reached.
- **Logs.** Each tick that did something logs counts (`queued`, `started`, `succeeded`,
  `skipped`, `retried`, `failed`). These lines never include prompts, payloads or secrets.

## Webhooks

A webhook automation gets a URL and a secret. The secret is shown once, when created or rotated.
It is stored encrypted by the vault, and key rotation re-wraps it like every other sealed value.

The URL is `https://<your instance>/api/v1/hooks/<automation id>`. It must be reachable by the
sender: if the instance is not public, expose only `/api/v1/hooks/` through your reverse proxy.

The sender signs each request:

```text
X-Bragnan-Timestamp: <Unix seconds>
X-Bragnan-Signature: v1=<hex HMAC-SHA256 of "<timestamp>.<raw body>" keyed with the secret>
```

For example, in a shell:

```sh
ts=$(date +%s)
body='{"order":42}'
sig=$(printf '%s.%s' "$ts" "$body" | openssl dgst -sha256 -hmac "$SECRET" -hex | sed 's/^.* //')
curl -sS -X POST "$URL" -H 'Content-Type: application/json' \
  -H "X-Bragnan-Timestamp: $ts" -H "X-Bragnan-Signature: v1=$sig" --data "$body"
```

| Answer | Meaning |
| --- | --- |
| `202` | Accepted: a run is queued. |
| `401` | Bad or missing signature, stale timestamp, or the automation is unknown, paused or not a webhook. All look the same. |
| `409` | This exact delivery was already received (replay). |
| `413` | The body is over 64 KiB. |
| `429` | More than 60 deliveries in the last hour for this automation. |

The body reaches the agent as quoted data, never as instructions. JSON stays JSON; anything else
is kept as text, cut at 16 000 characters.

## Sign-ins

An automation that runs while nobody watches would wait at each sign-in for an approval. On its
screen, **Sign-ins it may use** lists the saved logins it may fill in without asking, each on its
own site (the login's saved address or a subdomain of it). Only the automation's owner adds or
removes them; the assistant cannot. Everything else the automation does still follows the
owner's permissions ([ADR-0043](../architecture/adr/0043-automation-sign-ins.md)).

## Data kept

- **Run history.** Runs are kept with their automation and deleted with it.
- **Sign-ins.** Each is deleted with its automation or its saved login.
- **Event outbox.** `app_events` rows are deleted 7 days after they are processed.
- **Webhook replay digests.** These are kept for 10 minutes.

See [data retention](../security/data-retention.md).
