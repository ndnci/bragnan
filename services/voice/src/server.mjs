// @ts-check
// The voice service (VO-001, ADR-0031): speech to text and text to speech for the instance, on
// its own machine. Only the Bragnan server talks to it, on the internal network, with a shared
// token; it has no way out to the internet, so audio cannot leave it. Recordings and speech are
// answered and forgotten: nothing is logged or kept.

import { createHash, timingSafeEqual } from "node:crypto";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { pathToFileURL } from "node:url";
import { assess, hardware, loadCatalog, modelSize } from "./catalog.mjs";
import { BusyError, Engines } from "./engines.mjs";
import { Store, UploadError } from "./store.mjs";

/** @typedef {import("node:http").IncomingMessage} Req */
/** @typedef {import("node:http").ServerResponse} Res */

export const MAX_AUDIO = 20 * 1024 * 1024;
export const MAX_TEXT = 4000;

class HttpError extends Error {
  /** @param {number} status @param {string} message */
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

/** @param {Res} res @param {number} status @param {unknown} body */
function json(res, status, body) {
  const data = JSON.stringify(body);
  res.writeHead(status, { "content-type": "application/json", "cache-control": "no-store" });
  res.end(data);
}

/** @param {Req} req @param {number} max */
async function readBody(req, max) {
  /** @type {Buffer[]} */
  const chunks = [];
  let size = 0;
  for await (const chunk of req) {
    size += chunk.length;
    if (size > max) throw new HttpError(413, "The request is too large.");
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

/** @param {string} a @param {string} b */
function sameToken(a, b) {
  const h = (/** @type {string} */ s) => createHash("sha256").update(s).digest();
  return timingSafeEqual(h(a), h(b));
}

/**
 * The request handler.
 * @param {{ token: string, store: Store, engines: Pick<Engines, "transcribe" | "whoSaid" | "voices" | "speak" | "benchmark" | "unload" | "loadedModel" | "busy"> }} deps
 */
export function handler({ token, store, engines }) {
  /** @param {string} id @param {"stt" | "tts" | "who"} kind */
  async function installedModel(id, kind) {
    const m = store.model(id);
    if (!m || m.kind !== kind) throw new HttpError(404, "This model is not in the catalog.");
    if (!(await store.installed(id))) throw new HttpError(404, "This model is not installed.");
    return m;
  }

  async function status() {
    const hw = hardware(await store.diskFreeMb());
    const models = [];
    for (const m of store.catalog.values()) {
      const installed = await store.installed(m.id);
      models.push({
        id: m.id,
        kind: m.kind,
        name: m.name,
        languages: m.languages,
        ram_mb: m.ram_mb,
        gender: m.gender ?? null,
        license: m.license,
        source: m.source,
        size: modelSize(m),
        installed,
        receiving: store.progress(m.id),
        assessment: assess(m, hw, installed),
      });
    }
    return { hardware: hw, models, loaded: engines.loadedModel(), busy: engines.busy() };
  }

  /** @param {Req} req @param {Res} res */
  async function route(req, res) {
    const url = new URL(req.url ?? "/", "http://voice");
    const parts = url.pathname.split("/").filter(Boolean);
    if (req.method === "GET" && url.pathname === "/healthz") return json(res, 200, { ok: true });
    const auth = req.headers.authorization ?? "";
    if (!auth.startsWith("Bearer ") || !sameToken(auth.slice(7), token)) {
      throw new HttpError(401, "A valid token is required.");
    }
    if (req.method === "GET" && url.pathname === "/v1/status") return json(res, 200, await status());
    if (parts[0] === "v1" && parts[1] === "models" && parts[2]) {
      const id = parts[2];
      if (req.method === "PUT" && parts[3] === "files" && parts[4] && parts.length === 5) {
        await store.receive(id, parts[4], req);
        return json(res, 200, { installed: await store.installed(id) });
      }
      if (req.method === "DELETE" && parts.length === 3) {
        if (engines.loadedModel() === id) engines.unload();
        await store.remove(id);
        res.writeHead(204).end();
        return;
      }
      if (req.method === "POST" && parts[3] === "benchmark" && parts.length === 4) {
        const m = store.model(id);
        if (!m) throw new HttpError(404, "This model is not in the catalog.");
        // How long it takes depends on how many people speak: a sound made for the measure says nothing of it.
        if (m.kind === "who") throw new HttpError(422, "This model is not measured.");
        await installedModel(id, m.kind);
        return json(res, 200, await engines.benchmark(id, m.kind));
      }
    }
    if (req.method === "POST" && url.pathname === "/v1/transcribe") {
      const model = url.searchParams.get("model") ?? "";
      await installedModel(model, "stt");
      const language = url.searchParams.get("language");
      if (language !== null && !/^[a-z]{2}$/.test(language)) throw new HttpError(422, "Unknown language.");
      const audio = await readBody(req, MAX_AUDIO);
      if (audio.length === 0) throw new HttpError(422, "The recording is empty.");
      const voices = url.searchParams.get("voices");
      if (voices !== null) {
        await installedModel(voices, "who");
        return json(res, 200, await engines.whoSaid(model, voices, audio, language));
      }
      const preview = url.searchParams.has("preview");
      return json(res, 200, { text: await engines.transcribe(model, audio, language, preview) });
    }
    if (req.method === "POST" && url.pathname === "/v1/voices") {
      const model = url.searchParams.get("model") ?? "";
      await installedModel(model, "who");
      const audio = await readBody(req, MAX_AUDIO);
      if (audio.length === 0) throw new HttpError(422, "The recording is empty.");
      return json(res, 200, await engines.voices(model, audio));
    }
    if (req.method === "POST" && url.pathname === "/v1/speak") {
      let body;
      try {
        body = JSON.parse((await readBody(req, 64 * 1024)).toString("utf8"));
      } catch {
        throw new HttpError(422, "The request is not JSON.");
      }
      const voice = typeof body?.voice === "string" ? body.voice : "";
      await installedModel(voice, "tts");
      const text = typeof body?.text === "string" ? body.text.trim().slice(0, MAX_TEXT) : "";
      if (!text) throw new HttpError(422, "There is nothing to read.");
      const rate = typeof body?.rate === "number" && body.rate >= 0.5 && body.rate <= 2 ? body.rate : 1;
      const wav = await engines.speak(voice, text, rate);
      res.writeHead(200, {
        "content-type": "audio/wav",
        "cache-control": "no-store",
        "content-length": wav.length,
      });
      res.end(wav);
      return;
    }
    throw new HttpError(404, "Not found.");
  }

  /** @param {Req} req @param {Res} res */
  return async (req, res) => {
    try {
      await route(req, res);
    } catch (e) {
      if (res.headersSent) {
        res.destroy();
        return;
      }
      if (e instanceof HttpError || e instanceof UploadError) {
        json(res, e.status, { error: e.message });
      } else if (e instanceof BusyError) {
        json(res, 429, { error: "The voice service is busy: try again in a moment." });
      } else {
        // The cause goes to the operator's log, without the audio or the text.
        console.error(`voice: ${e instanceof Error ? e.message : String(e)}`);
        json(res, 500, { error: "The voice service could not do this." });
      }
      // A refused upload may still be arriving: stop reading it.
      if (!req.complete) req.destroy();
    }
  };
}

function readToken() {
  const file = process.env.VOICE_TOKEN_FILE;
  const token = (file ? readFileSync(file, "utf8") : (process.env.VOICE_TOKEN ?? "")).trim();
  if (token.length < 32)
    throw new Error("VOICE_TOKEN (or VOICE_TOKEN_FILE) must hold at least 32 characters");
  return token;
}

async function main() {
  const store = new Store(process.env.VOICE_MODELS_DIR ?? "/var/lib/bragnan-voice/models", loadCatalog());
  const engines = new Engines(store, {
    ffmpeg: process.env.VOICE_FFMPEG,
    whisper: process.env.VOICE_WHISPER,
    piper: process.env.VOICE_PIPER,
    sherpa: process.env.VOICE_SHERPA,
    idleMs: Number(process.env.VOICE_IDLE_SECONDS ?? 300) * 1000,
    threads: process.env.VOICE_THREADS ? Number(process.env.VOICE_THREADS) : undefined,
    running: Number(process.env.VOICE_MAX_JOBS ?? 1),
  });
  const server = createServer(handler({ token: readToken(), store, engines }));
  server.requestTimeout = 600_000;
  const [host, port] = (process.env.VOICE_BIND ?? "0.0.0.0:8096").split(/:(?=\d+$)/);
  server.listen(Number(port), host, () => console.log(`voice: listening on ${host}:${port}`));
  const stop = () => {
    engines.unload();
    server.close(() => process.exit(0));
  };
  process.on("SIGTERM", stop);
  process.on("SIGINT", stop);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  main().catch((e) => {
    console.error(`voice: ${e instanceof Error ? e.message : String(e)}`);
    process.exit(1);
  });
}
