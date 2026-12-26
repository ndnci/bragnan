# Health center

Open **Health** from the menu. Everyone sees the checks about their own account; administrators
also see the checks about the instance. The page refreshes every minute, or on **Check again**.

Each check has a category and a status.

| Category | Meaning |
|---|---|
| Required | Bragnan does not work properly without it |
| Recommended | Bragnan works, but you are exposed to loss or misuse |
| Optional | A feature you may not need |

| Status | Meaning |
|---|---|
| Critical | Something is broken now |
| Needs attention | Works, but should be fixed |
| Unknown | Bragnan cannot tell. Never counted as OK |
| Not set up | An optional feature that is off |
| OK | Checked and fine |

## Checks

| Check | Who sees it | What it looks at | How to fix it |
|---|---|---|---|
| Your sign-in | everyone | two-step sign-in or a passkey on your account | My Bragnan → Security |
| Your devices and tokens | everyone | your devices and API tokens that nothing used for 90 days | **Close them all**, or one by one in My Bragnan |
| Database | admins | the database answers, no migration is pending | `bragnan db migrate`, then restart |
| Background worker | admins | a worker reported in the last two minutes | start the worker service (`docker compose up -d worker`) |
| Background jobs | admins | failed jobs, jobs waiting for more than five minutes | [Server activity](server-activity.md) says which; then the worker and its logs |
| Disk space | admins | free space where the storage directory lives: critical under 2 GiB or 2 %, warning under 10 GiB or 10 % | free space or grow the disk |
| Memory | admins | free memory, within the container limit when there is one | give the container more memory |
| The server | admins | the load, the memory and the worker's own limit, for the whole server. When they stay bad for two minutes, Bragnan's optional work waits (ADR-0127) | `top` on the server says which programs are responsible |
| Given up for now | admins | what Bragnan tried several times, then stopped trying: a mailbox, the index of the memory, Python for the apps, a science kit | fix the reason shown, then **Try again now** (`POST /api/v1/admin/health/recheck`) |
| Limits often reached | admins | the limits people waited for at least three times in a day, in the last seven days: programs and workshops of the sandbox, requests at the same time | **Change the limit**, when this server has room for more (ADR-0142) |
| HTTPS | admins | the public URL uses HTTPS (not needed on `localhost`) | put Bragnan behind a reverse proxy with a certificate ([Compose](docker-compose.md)) |
| Vault keys | admins | every secret uses the newest master key | `bragnan vault rotate` |
| Language models | admins | at least one model provider | My Bragnan → Models |
| Spending limits | admins | at least one budget | Administration → Limits & prices |
| Backups | admins | whether the last backup is recent and worked, unless your host makes them | Administration → Server, or `./install.sh backup` on a schedule; test `./install.sh restore` ([Installing](install.md)) |
| Code sandbox | admins | whether programs start in it, with the container engine's own message when they do not | [When nothing starts](sandbox.md#when-nothing-starts), then **Try again now** |
| Web search | admins | whether a search service is set up; SearXNG is asked whether it answers, the others are not, since each search counts | Administration → Connected services |
| Memory search | admins | whether memories and files are also found by what they mean | Administration → Memory search |
| Chat apps | admins | the chat apps people can talk to Bragnan from | Administration → Chat apps and phones |
| Email, malware scan, single sign-on | admins | whether they are set up (and, for ClamAV, whether it answers) | Administration → Outgoing email (or `BRAGNAN_SMTP_*`), `BRAGNAN_CLAMAV_ADDR`, Administration → Single sign-on |

### Security

The view **Security** keeps the checks about what somebody could do here: the sign-ins, HTTPS, the vault keys, the sandbox, updates, and how the
instance is set up ([ADR-0198](../architecture/adr/0198-security-check.md)):

| Check | What it looks at | How to fix it |
|---|---|---|
| Administrator sign-in | who runs the instance with a password alone | each adds two-step sign-in or a passkey |
| Freedom of the assistant | whether it acts without asking for people who do not run the instance, or no longer asks for what always does | Administration → Autonomy |
| Sensitive features | the features that open a way in or let something out, and are on | Administration → Features |
| New accounts | whether a first sign-in creates an account, at a service where anybody can have one | Administration → Single sign-on |
| Accounts nobody uses | accounts without a sign of life for 180 days | Administration → Members |
| Privacy of backups | whether the last backup is encrypted | `./install.sh backup --age-recipient age1…` ([Installing](install.md)) |

Some of these are choices. **Leave it as it is** takes a check out of what needs attention; it comes back when what it finds changes, such as one
more sensitive feature. Who accepted it is in the audit log.

Once a week, administrators get a message when something new needs care. **Administration → Features → Weekly security check** turns it off.
`bragnan doctor` says the same on the server, with what to do.

The worker reports every time it looks for expired jobs; reports older than a day are deleted.

The same checks are available to scripts at `GET /api/v1/health` (a session or a personal API
token).

## Diagnostics

Administrators can **Download diagnostics** (`GET /api/v1/admin/diagnostics`). The file holds the
version, the operating system, the applied and pending migrations, the workers, the check results,
and for each setting only whether it is set. It contains no secrets, addresses, names, emails or
personal data. Read it before attaching it to a bug report.

`/healthz` and `/readyz` stay the probes for load balancers and container health checks.

## Metrics

Set `BRAGNAN_METRICS_ENABLED=true` to serve Prometheus metrics at `GET /metrics` on
`BRAGNAN_METRICS_ADDR` (`127.0.0.1:9464` by default). This is a separate listener: the public
address never serves metrics. In the Compose deployment the API listens on `0.0.0.0:9464` inside
the internal network, which is not published; run Prometheus on that network and scrape
`http://api:9464/metrics`.

| Metric | Type | Meaning |
|---|---|---|
| `bragnan_build_info{version}` | gauge | always 1, carries the version |
| `bragnan_http_requests_total{method,status}` | counter | requests answered; `status` is `2xx`, `4xx`… |
| `bragnan_http_request_duration_seconds` | histogram | time to answer |
| `bragnan_process_uptime_seconds` | gauge | seconds since the API started |
| `bragnan_db_pool_connections`, `bragnan_db_pool_idle_connections` | gauge | database connections of the API |
| `bragnan_jobs{status}` | gauge | background jobs per status (whole instance) |
| `bragnan_workers_alive` | gauge | workers that reported in the last two minutes |

Labels only take fixed values: no paths, users, workspaces or addresses.

## Logs

Logs go to standard output, as JSON with `BRAGNAN_LOG_FORMAT=json`. Each line carries the request
id; passwords, tokens, cookies and secrets are never logged. The Compose deployment rotates
container logs (5 files of 10 MB per service).

Without Docker, set `BRAGNAN_LOG_DIR` to also write `bragnan-api.YYYY-MM-DD.log` and
`bragnan-worker.YYYY-MM-DD.log`, a new file each day; Bragnan keeps the last
`BRAGNAN_LOG_KEEP_DAYS` (14) and deletes older ones.
