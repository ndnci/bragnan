// Load generator for scripts/measure-resources.sh: no dependency, Node's fetch only.
//
//   node scripts/measure/load.mjs setup  URL SETUP_TOKEN          → prints an API token
//   node scripts/measure/load.mjs seed   URL TOKEN TASKS MEMORIES
//   node scripts/measure/load.mjs api    URL TOKEN USERS SECONDS  → JSON latencies per request
//   node scripts/measure/load.mjs runs   URL TOKEN USERS SECONDS  → JSON latencies of whole runs
//
// Every request goes through the web app's address, as a browser's would.
import { performance } from "node:perf_hooks";

const [mode, base, arg1, arg2, arg3] = process.argv.slice(2);
const api = `${base.replace(/\/$/, "")}/api/v1`;

async function call(method, path, { token, cookie, csrf, body } = {}) {
  const headers = { origin: base };
  if (body !== undefined) headers["content-type"] = "application/json";
  if (token) headers.authorization = `Bearer ${token}`;
  if (cookie) headers.cookie = cookie;
  if (csrf) headers["x-csrf-token"] = csrf;
  const res = await fetch(`${api}${path}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  if (!res.ok) throw new Error(`${method} ${path}: ${res.status} ${text.slice(0, 200)}`);
  return { res, json: text ? JSON.parse(text) : undefined };
}

const words = (
  "garden plan lisbon trip roof quote plumber receipts seeds electricity passport train " +
  "budget terrace hotel alfama friend birthday dentist invoice meeting report draft review"
).split(" ");
const pick = (a) => a[Math.floor(Math.random() * a.length)];
const phrase = (n) => Array.from({ length: n }, () => pick(words)).join(" ");

function percentile(sorted, p) {
  if (sorted.length === 0) return null;
  return sorted[Math.min(sorted.length - 1, Math.floor((p / 100) * sorted.length))];
}
function summary(samples, seconds) {
  const out = {};
  for (const [name, list] of Object.entries(samples)) {
    const ok = list
      .filter((s) => s.ok)
      .map((s) => s.ms)
      .sort((a, b) => a - b);
    out[name] = {
      requests: list.length,
      errors: list.length - ok.length,
      per_second: +(list.length / seconds).toFixed(1),
      p50_ms: ok.length ? +percentile(ok, 50).toFixed(1) : null,
      p95_ms: ok.length ? +percentile(ok, 95).toFixed(1) : null,
      p99_ms: ok.length ? +percentile(ok, 99).toFixed(1) : null,
      first_error: list.find((s) => !s.ok)?.error ?? null,
    };
  }
  return out;
}

/** `users` loops running `step` until `seconds` have passed; each step records its own samples. */
async function loop(users, seconds, step) {
  const samples = {};
  const record = (name, ms, ok, error) => (samples[name] ??= []).push({ ms, ok, error });
  const end = performance.now() + seconds * 1000;
  await Promise.all(
    Array.from({ length: users }, async () => {
      while (performance.now() < end) await step(record);
    }),
  );
  return summary(samples, seconds);
}

async function timed(record, name, fn) {
  const t = performance.now();
  try {
    const r = await fn();
    record(name, performance.now() - t, true);
    return r;
  } catch (e) {
    record(name, performance.now() - t, false, String(e.message ?? e).slice(0, 300));
    return undefined;
  }
}

if (mode === "setup") {
  const password = `harbor-${Math.random().toString(36).slice(2)}-passphrase`;
  const { res } = await call("POST", "/setup/bootstrap", {
    body: {
      token: arg1,
      email: "measure@example.test",
      password,
      display_name: "Measure",
      agent_name: "Bragnan",
      locale: "en",
      timezone: "UTC",
    },
  });
  const cookies = res.headers.getSetCookie().map((c) => c.split(";")[0]);
  const csrf = cookies.find((c) => c.startsWith("bragnan_csrf="))?.split("=")[1];
  const cookie = cookies.join("; ");
  const { json } = await call("POST", "/me/tokens", {
    cookie,
    csrf,
    body: { name: "Resource measurements", access: "full", expires_in_days: 1, password },
  });
  // The offline model of the demo mode: runs cost no money and no network.
  await call("POST", "/providers", {
    token: json.token,
    body: { kind: "fake", shared: true, default_model: "bragnan-offline-echo" },
  });
  console.log(json.token);
} else if (mode === "seed") {
  const [token, tasks, memories] = [arg1, Number(arg2), Number(arg3)];
  for (let i = 0; i < tasks; i++) {
    await call("POST", "/tasks", { token, body: { title: `${phrase(4)} ${i}`, priority: i % 5 } });
  }
  for (let i = 0; i < memories; i++) {
    await call("POST", "/memory/items", { token, body: { content: `${phrase(10)} (${i})` } });
  }
} else if (mode === "api") {
  const [token, users, seconds] = [arg1, Number(arg2), Number(arg3)];
  // A mix close to what the apps do: mostly reads, some writes and searches.
  const mix = [
    [20, "GET /me", () => call("GET", "/me", { token })],
    [25, "GET /tasks", () => call("GET", "/tasks", { token })],
    [10, "POST /tasks", () => call("POST", "/tasks", { token, body: { title: phrase(4) } })],
    [15, "GET /memory/items", () => call("GET", "/memory/items", { token })],
    [15, "POST /memory/search", () => call("POST", "/memory/search", { token, body: { query: phrase(3) } })],
    [10, "GET /runs/recent", () => call("GET", "/runs/recent", { token })],
    [5, "GET /stats", () => call("GET", "/stats?days=30", { token })],
  ];
  const total = mix.reduce((s, [w]) => s + w, 0);
  console.log(
    JSON.stringify(
      await loop(users, seconds, async (record) => {
        let r = Math.random() * total;
        const [, name, fn] = mix.find(([w]) => (r -= w) < 0) ?? mix[0];
        await timed(record, name, fn);
      }),
    ),
  );
} else if (mode === "runs") {
  const [token, users, seconds] = [arg1, Number(arg2), Number(arg3)];
  console.log(
    JSON.stringify(
      await loop(users, seconds, async (record) => {
        await timed(record, "run (request to answer)", async () => {
          const { json } = await call("POST", "/runs", { token, body: { text: phrase(8), new_topic: true } });
          const id = json.run?.id ?? json.run_id ?? json.id;
          for (;;) {
            await new Promise((r) => setTimeout(r, 50));
            const { json: run } = await call("GET", `/runs/${id}`, { token });
            if (run.status === "succeeded") return;
            if (["failed", "cancelled", "waiting_user", "paused"].includes(run.status)) {
              throw new Error(`${run.status}: ${run.error_code ?? ""} ${run.error_message ?? ""}`.trim());
            }
          }
        });
      }),
    ),
  );
} else {
  console.error("usage: load.mjs setup|seed|api|runs …");
  process.exit(2);
}
