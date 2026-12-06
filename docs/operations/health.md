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
| Your sign-in | everyone | two-step sign-in or a passkey on your account | Your account → Security |
| Database | admins | the database answers, no migration is pending | `bragnan db migrate`, then restart |
| Background worker | admins | a worker reported in the last two minutes | start the worker service (`docker compose up -d worker`) |
| Background jobs | admins | failed jobs, jobs waiting for more than five minutes | check the worker and its logs |
| Disk space | admins | free space where the storage directory lives: critical under 2 GiB or 2 %, warning under 10 GiB or 10 % | free space or grow the disk |
| Memory | admins | free memory, within the container limit when there is one | give the container more memory |
| HTTPS | admins | the public URL uses HTTPS (not needed on `localhost`) | put Bragnan behind a reverse proxy with a certificate ([Compose](docker-compose.md)) |
| Vault keys | admins | every secret uses the newest master key | `bragnan vault rotate` |
| Administrator sign-in | admins | administrators without two-step sign-in or a passkey | ask them to add one |
| Language models | admins | at least one model provider | Settings → Models |
| Spending limits | admins | at least one budget | Settings → Budgets |
| Backups | admins | always **unknown**: backups are made outside Bragnan | run `make backup` on a schedule and test `make restore` |
| Email, malware scan, single sign-on | admins | whether they are set up (and, for ClamAV, whether it answers) | `BRAGNAN_SMTP_*`, `BRAGNAN_CLAMAV_ADDR`, `BRAGNAN_OIDC_*` |

The worker reports every time it looks for expired jobs; reports older than a day are deleted.

The same checks are available to scripts at `GET /api/v1/health` (a session or a personal API
token).

## Diagnostics

Administrators can **Download diagnostics** (`GET /api/v1/admin/diagnostics`). The file holds the
version, the operating system, the applied and pending migrations, the workers, the check results,
and for each setting only whether it is set. It contains no secrets, addresses, names, emails or
personal data. Read it before attaching it to a bug report.

`/healthz` and `/readyz` stay the probes for load balancers and container health checks.
