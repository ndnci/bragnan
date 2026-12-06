# Statistics

Open **Statistics** from the menu. Everyone sees their own figures; instance administrators can
switch to **Everyone on this instance**. Days are UTC days.

What is shown for the chosen period (7, 30, 90 or 365 days):

- **Cost, tokens, runs, storage.** Cost counts only calls with a known price in the instance
  currency. Calls without one are counted separately: their cost is unknown, not zero.
- **Day by day**: cost, tokens or runs per day, with a table view.
- **Breakdown** by model, provider, agent, workspace and (for administrators) person.
- **Runs**: succeeded, failed, cancelled, in progress, started by automations, median duration
  and the duration within which 95 % finished.
- **Where the cost comes from**: cost from tokens the providers reported versus tokens Bragnan
  estimated (when a provider reports none), calls without a price, cached input tokens and what
  caching saved.

Savings method: for each call, cached input tokens × (input price − cached input price), using
the price in force for that call. A price without a cached input price counts as no saving.

## Exports

**Export** downloads the usage as CSV or JSON: one line per day, workspace, person, agent,
provider and model, with calls, tokens, cost (decimal, in the instance currency), calls without a
price, estimated calls and savings. In CSV, names that start with `=`, `+`, `-` or `@` are
prefixed with `'` so spreadsheets show them as text. The API is `GET /api/v1/stats` and
`GET /api/v1/stats/export?format=csv|json&days=30&everyone=false`.

## Retention

Model usage is kept call by call for `BRAGNAN_USAGE_DETAIL_DAYS` (90 by default, at least 62 so
monthly budgets always read detailed calls). The daily maintenance job then rolls older calls up
into daily totals and deletes them. Statistics and budgets read both, so totals do not change
when calls are rolled up, and budgets over the whole history keep counting them. Runs and files
follow their own retention ([data retention](../security/data-retention.md)).
