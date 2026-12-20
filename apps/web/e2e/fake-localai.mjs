// Test-only stand-in for LocalAI (ADR-0087) for the end-to-end run (scripts/e2e.sh starts it on
// 127.0.0.1:$PORT and gives the API and the worker its address and $TOKEN). It answers like the
// version of crates/local-models/localai.txt on the paths Bragnan uses, downloads and runs nothing:
// a download fills up in a few seconds, except the one of $SLOW, which the story stops.
// Never use it outside tests.
import { randomUUID } from "node:crypto";
import { createServer } from "node:http";

const port = Number(process.env.PORT ?? 18102);
const token = process.env.TOKEN ?? "";
const slow = process.env.SLOW ?? "";
if (token.length < 32) throw new Error("TOKEN must be at least 32 characters");

const GiB = 2 ** 30;
const SIZE = 153_406_304;
const SECONDS = 5;
const models = new Map();
const jobs = new Map();
let settings = {
  max_active_backends: 1,
  watchdog_idle_timeout: "15m0s",
  memory_reclaimer_threshold: 0.9,
};

const canDo = (name) =>
  /^(sd-|flux|z-image)/i.test(name)
    ? ["FLAG_IMAGE"]
    : /^bge-/.test(name)
      ? ["FLAG_EMBEDDINGS"]
      : ["FLAG_CHAT", "FLAG_COMPLETION"];

function download(name) {
  const job = randomUUID();
  jobs.set(job, { name, since: Date.now(), seconds: name === slow ? 3600 : SECONDS });
  return job;
}

/** Where a job is now; a finished download is an installed model. */
function progress(job) {
  const j = jobs.get(job);
  if (!j) return null;
  if (j.done) return { processed: true, error: null };
  const part = Math.min((Date.now() - j.since) / 1000 / j.seconds, 1);
  if (part === 1) {
    j.done = true;
    models.set(j.name, {
      size: SIZE,
      config: { name: j.name, context_size: 128_000, options: ["use_jinja:true"] },
    });
    return { processed: true, error: null };
  }
  return {
    processed: false,
    progress: part * 100,
    current_bytes: Math.round(SIZE * part),
    total_bytes: SIZE,
  };
}

const send = (res, status, body) => {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
};

async function read(req) {
  let text = "";
  for await (const chunk of req) text += chunk;
  return text ? JSON.parse(text) : {};
}

createServer(async (req, res) => {
  const path = decodeURIComponent(new URL(req.url ?? "/", `http://127.0.0.1:${port}`).pathname);
  if (req.headers.authorization !== `Bearer ${token}`) return send(res, 401, { error: "unauthorized" });
  const body = await read(req);
  const is = (method, start) =>
    req.method === method && path.startsWith(start) ? path.slice(start.length) : null;

  if (path === "/readyz") return send(res, 200, {});
  if (path === "/api/resources")
    return send(res, 200, {
      cpu: { logical_cores: 8 },
      ram: { total: 16 * GiB },
      disk: { available: 200 * GiB },
      gpus: [],
    });
  if (path === "/api/models/storage")
    return send(res, 200, { models: [...models].map(([name, m]) => ({ name, size_bytes: m.size })) });
  if (path === "/api/models/capabilities")
    return send(res, 200, {
      data: [...models.keys()].map((id) => ({ id, capabilities: canDo(id), context_size: 8192 })),
    });
  if (path === "/api/settings") {
    if (req.method === "POST") settings = body;
    return send(res, 200, settings);
  }
  if (path === "/backend/shutdown") return send(res, 200, {});
  if (path === "/models/import-uri") return send(res, 200, { uuid: download(body.uri.split("/").pop()) });

  const asked = is("POST", "/api/models/install/");
  if (asked) return send(res, 200, { jobID: download(asked) });
  const removed = is("POST", "/api/models/delete/");
  if (removed) {
    models.delete(removed);
    const job = randomUUID();
    jobs.set(job, { name: removed, done: true });
    return send(res, 200, { jobID: job });
  }
  const followed = is("GET", "/models/jobs/");
  if (followed) {
    const p = progress(followed);
    return p ? send(res, 200, p) : send(res, 404, {});
  }
  const stopped = is("POST", "/api/operations/");
  if (stopped) {
    jobs.delete(stopped.replace(/\/cancel$/, ""));
    return send(res, 200, {});
  }
  // What was set is in the model's file: JSON is YAML too.
  const file = is("GET", "/api/models/edit/");
  if (file && models.has(file))
    return send(res, 200, { name: file, config: JSON.stringify(models.get(file).config) });
  const name = path.replace(/^\/api\/models\/config-json\//, "");
  const model = models.get(name);
  if (!model) return send(res, 404, {});
  if (req.method === "PATCH") Object.assign(model.config, body);
  send(res, 200, model.config);
}).listen(port, "127.0.0.1");
