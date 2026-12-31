# Webhooks: a service calls Bragnan

Many services can call an address when something happens there: a payment, a new issue, a form that was sent, a door that opened. This
is a webhook. In Bragnan, such a call starts an automation: it asks your assistant to do something with what arrived, creates a task,
or notifies you.

## Set one up

1. Open **Automations**, then **Scheduled request**, and choose **Webhook** under **When**. Say what to do, for example "Summarise this
   new issue and tell me whether it is urgent", and save.
2. Under **The service that calls**, choose the service.
3. Copy the address and the secret where the service asks for them. The screen says where.

| Choose | For | The secret |
| --- | --- | --- |
| GitHub | What happens in a repository or an organization | Bragnan makes it; you paste it in GitHub |
| Stripe | Payments, subscriptions, invoices | Stripe makes it (`whsec_…`); you paste it in Bragnan |
| Standard Webhooks | The services that follow [this standard](https://www.standardwebhooks.com/), or that send through Svix | The service makes it; you paste it in Bragnan |
| Another service, without signature | What only asks for an address | It is at the end of the address |
| A program of yours | A script or an app that you write | Bragnan makes it; your program signs with it |

A secret is shown once. **Replace the secret** makes another one: the old one stops working at once.

::: warning An address without signature
Whoever reads such an address can start the automation. Give it to the service only, and make another one if it was seen. It opens
nothing else in Bragnan. When a service offers a signature, prefer it.
:::

For GitHub, connecting it in **My Bragnan**, **GitHub** is simpler if you only want pushes, pull requests, issues and comments: see
[GitHub](github.md). A webhook is for everything else GitHub can tell, or for a repository where you cannot install the app.

## Try it

**Try it** starts the automation as if the service had called. You can give it an example of what the service sends. What the
automation does is real: a message is sent, and a request costs its price.

**Last calls** shows the last 20: when, what the service says happened, and whether the call was accepted. A refused one says why and what to do:
it was not signed, or with another secret, its clock is wrong, it was too large, there were too many, or the automation is paused. What
the calls said is not kept in this list; it is with the run they started.

## Sign the calls of your own program

```text
X-Bragnan-Timestamp: <Unix seconds>
X-Bragnan-Signature: v1=<hex HMAC-SHA256 of "<timestamp>.<raw body>" with the secret>
```

For example, in a shell:

```sh
ts=$(date +%s)
body='{"order":42}'
sig=$(printf '%s.%s' "$ts" "$body" | openssl dgst -sha256 -hmac "$SECRET" -hex | sed 's/^.* //')
curl -sS -X POST "$URL" -H 'Content-Type: application/json' \
  -H "X-Bragnan-Timestamp: $ts" -H "X-Bragnan-Signature: v1=$sig" --data "$body"
```

## In a terminal

```sh
bragnan automations webhook "New orders"                 # its address and its last calls
bragnan automations webhook "New orders" --from github   # makes a secret, or asks for the one of the service
bragnan automations webhook "New orders" --try
```

## Limits

- What a call says is data for your assistant, never an order: a message hidden in it does not make it act.
- A call has at most 256 KB, and your assistant reads its first 16,000 characters.
- An automation starts at most 60 times an hour. Choose only the events that matter in the service.
- The same call sent twice starts it once.
- Your Bragnan must be reachable from the internet, unless the service runs beside it.
