# The `bragnan` command

`bragnan` administers an instance from a shell on the server. It ships in the server image next
to the API and the worker, and reads the same environment as they do, so with Docker Compose run
it in the `api` container:

```sh
docker compose exec api bragnan doctor
```

From a source checkout, `cargo run -p bragnan-cli -- <command>` does the same with your `.env`.
Every command has `--help`.

To talk to your assistant from your own computer, see [Bragnan in a terminal](../guide/terminal.md): another
program, that needs no access to the server.

Nothing it prints contains a secret, except the one-time setup link and an API token you have
just asked for. Commands that read the database refuse to run while migrations are pending.

## First start and checks

| Command | What it does |
|---|---|
| `bragnan setup` | Applies migrations and prints a one-time setup link for the first administrator (the same as `bragnan admin bootstrap-token`). Refused once the instance is set up. |
| `bragnan config check` | Validates the configuration, shows what it sets (never secrets), and checks the files it points at: the vault key file must be readable by its owner only, and the storage, app data and log folders must be writable. Exits with 1 on a problem. |
| `bragnan doctor` | Runs the instance checks of the health center (database, worker, queue, disk, memory, HTTPS, vault keys, sign-in of administrators, models, budgets, backups, email, malware scan, single sign-on, updates, and the [security](health.md#security) of how it is set up). Exits with 1 when one is critical. [Health](health.md) explains each check. |
| `bragnan status [--url URL]` | Asks the API's readiness probe; used by container health checks. |
| `bragnan db migrate` / `db status` | Applies or lists migrations. |

## Updates

| Command | What it does |
|---|---|
| `bragnan update status` | This version, the channel, the last check and the newer releases it found. |
| `bragnan update check` | Queues a check of the signed release manifest now; the worker runs it. |

Installing a release is done by changing `BRAGNAN_VERSION` and pulling the images; see
[Updates](updates.md). Back up first.

## Accounts and access

| Command | What it does |
|---|---|
| `bragnan admin reset-two-factor --email E` | Turns two-step sign-in off for someone who lost their authenticator and recovery codes. |
| `bragnan admin robot-check-off` | Turns the [check against robots](sign-in-security.md) of the sign-in off, when nobody can pass it any more. The running server takes it up at once. |
| `bragnan admin give-role --email E --role R` | Gives an account one of the [roles](../guide/roles.md) that come with Bragnan (`owner`, `administrator`, `manager`, `member`, `restricted`, `guest`): the way back in when no owner can sign in. |
| `bragnan token list --email E` | The API tokens that still work for an account (name, first characters, access, expiry, last use). |
| `bragnan token create --email E --name N [--access read\|full] [--days 30]` | Creates a token for an account that runs the instance and shows it once, for scripts such as `bragnan app submit`. Other people create their own tokens in Settings. Like every API token it acts as the person and never with administrator powers. |
| `bragnan token revoke --email E <id>` | Revokes a token, for example one that leaked. |

Tokens created or revoked here are recorded in the audit log as done from the command line.

## Agents

| Command | What it does |
|---|---|
| `bragnan agent status` | Whether agents are stopped for the whole instance, and which accounts stopped their own. |
| `bragnan agent pause` | Stops every agent of the instance at once (the administrator kill switch). |
| `bragnan agent pause --email E` | Stops one account's agent and cancels its runs. |
| `bragnan agent resume [--email E]` | Lets agents run again. Accounts that stopped their own agent stay stopped. |

## Background tasks

The worker runs background tasks from a queue (summaries, imports, re-encryption, update
checks…).

| Command | What it does |
|---|---|
| `bragnan task list [--status S] [--limit N]` | Counts per queue and status, then the latest tasks with their last error. Payloads are never shown. |
| `bragnan task retry <id>` | Runs a task that gave up (`dead`) once more. |
| `bragnan task cancel <id>` | Cancels a task that has not started. |

## Other commands

- `bragnan vault status` / `vault rotate`: master key versions and re-encryption
  (see [the vault ADR](../architecture/adr/0006-vault-envelope-encryption.md)).
- `bragnan embeddings …`: local embedding models ([Local embeddings](local-embeddings.md)).
- `bragnan eval …`: reproducible memory evaluation ([Evaluation](evaluation.md)).
- `bragnan app …`: build, sign, check and submit apps; manage the catalogue
  ([Apps](../apps/README.md), [Registries](../apps/registry.md)).
- `bragnan release …`: release signing, for maintainers only ([Updates](updates.md)).
- `bragnan demo seed`: a fictional demo account, refused in production.
- `bragnan openapi`: prints the OpenAPI document.

Backups and restores are not `bragnan` commands: they need the database tools and the volumes,
which the server container deliberately does not reach. On an instance installed with Compose,
use `./install.sh backup` and `./install.sh restore` ([Installing](install.md)); on the
development stack, `make backup` and `make restore` (encrypted with `age` when
`BACKUP_AGE_RECIPIENT` is set).
