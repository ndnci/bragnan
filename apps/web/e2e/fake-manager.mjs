// Test-only stand-in for the manager (ADR-0063) for the end-to-end run (scripts/e2e.sh starts it on
// 127.0.0.1:$PORT and gives the API its address and $TOKEN). It answers like the real one, behind
// the same bearer token, but runs nothing: a job walks through its steps in a few seconds, then an
// installed part reads as running. Never use it outside tests.
import { randomUUID } from "node:crypto";
import { createServer } from "node:http";

const port = Number(process.env.PORT ?? 18096);
const token = process.env.TOKEN ?? "";
if (token.length < 32) throw new Error("TOKEN must be at least 32 characters");

const GiB = 2 ** 30;
const parts = new Map([
  ["antivirus", { installed: false, running: false }],
  ["voice", { installed: false, running: false }],
  ["sandbox", { installed: true, running: true }],
  ["relaynest", { installed: false, running: false }],
  ["models", { installed: true, running: true }],
  ["search", { installed: false, running: false }],
]);
// The memory of the services: [default, least], in MB, and what was chosen.
const memory = {
  api: [1024, 256],
  worker: [2048, 512],
  web: [512, 256],
  voice: [2048, 1024],
  models: [12288, 1024],
  antivirus: [3072, 2048],
  search: [512, 256],
  signal: [768, 384],
};
const chosen = new Map();
let job = null;
let log = [];

const steps = {
  update: ["verifying", "finishing", "backing_up", "downloading", "starting"],
  restore: ["verifying", "finishing", "backing_up", "restoring", "starting"],
  other: ["preparing"],
};

function start(action) {
  const id = randomUUID();
  const flow = steps[action.kind] ?? steps.other;
  job = {
    id,
    action,
    state: "running",
    step: flow[0],
    started_at: new Date().toISOString(),
    finished_at: null,
    error: null,
  };
  log = [`${new Date().toISOString()} ${action.kind} started`];
  flow.forEach((step, i) =>
    setTimeout(() => {
      if (job?.id !== id) return;
      job.step = step;
      log.push(`${new Date().toISOString()} ${step}`);
    }, i * 800),
  );
  setTimeout(
    () => {
      if (job?.id !== id) return;
      const part = parts.get(action.component);
      if (action.kind === "memory") chosen.set(action.service, action.mb);
      if (action.kind === "install" && part) Object.assign(part, { installed: true, running: true });
      if (action.kind === "uninstall" && part) Object.assign(part, { installed: false, running: false });
      job = { ...job, state: "done", finished_at: new Date().toISOString() };
      log.push(`${new Date().toISOString()} done`);
    },
    // A backup leaves the time to hide its window and to come back to it.
    flow.length * 800 + (action.kind === "backup" ? 6000 : 1500),
  );
  return job;
}

const send = (res, status, body, type = "application/json") => {
  res.writeHead(status, { "content-type": type });
  res.end(type === "application/json" ? JSON.stringify(body) : body);
};

createServer((req, res) => {
  const url = new URL(req.url ?? "/", `http://127.0.0.1:${port}`);
  if (url.pathname === "/healthz") return send(res, 200, "", "text/plain");
  if (req.headers.authorization !== `Bearer ${token}`) return send(res, 401, { detail: "unauthorized" });
  if (req.method === "GET" && url.pathname === "/v1/status")
    return send(res, 200, {
      components: [...parts].map(([component, s]) => ({ component, ...s })),
      memory_bytes: 16 * GiB,
      memory_available_bytes: 9 * GiB,
      disk_free_bytes: 120 * GiB,
      gvisor: true,
      backups_encrypted: true,
      // Caddy is in front: verified domains get their certificates by themselves.
      tls: true,
      engine: "docker",
      folder: "/opt/bragnan",
      folder_of_root: true,
      backups_kept: 5,
      backups_kept_days: 30,
      backups_kept_gb: 0,
      backups: [
        {
          file: "bragnan-20270112T031500Z.tar",
          made_at: "2027-01-12T03:15:00Z",
          bytes: 3 * GiB,
          version: "0.1.0",
        },
        {
          file: "bragnan-20270111T031500Z.tar.age",
          made_at: "2027-01-11T03:15:00Z",
          bytes: 3 * GiB,
          blocked: "encrypted",
        },
      ],
      can_reboot: true,
      memory: Object.entries(memory).map(([service, [default_mb, least_mb]]) => ({
        service,
        installed: ["api", "worker", "web"].includes(service) || Boolean(parts.get(service)?.installed),
        mb: chosen.get(service) ?? default_mb,
        chosen: chosen.get(service) != null,
        default_mb,
        least_mb,
      })),
      job,
    });
  if (req.method === "GET" && url.pathname === "/v1/jobs/log")
    return send(res, 200, log.join("\n"), "text/plain");
  if (req.method === "POST" && url.pathname === "/v1/jobs") {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      let action;
      try {
        // An order: the action, and the limits of the backup it may make.
        action = JSON.parse(body).action;
      } catch {
        return send(res, 422, { detail: "unknown action" });
      }
      if (
        ![
          "update",
          "backup",
          "restore",
          "install",
          "uninstall",
          "main_domain",
          "memory",
          "restart",
          "reboot",
        ].includes(action?.kind)
      )
        return send(res, 422, { detail: "unknown action" });
      if (job?.state === "running") return send(res, 409, { detail: "another job is running" });
      send(res, 202, start(action));
    });
    return;
  }
  send(res, 404, { detail: "not found" });
}).listen(port, "127.0.0.1");
