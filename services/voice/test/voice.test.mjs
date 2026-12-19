// @ts-check
import { createHash } from "node:crypto";
import { mkdtemp, readFile, rm, access } from "node:fs/promises";
import { createServer } from "node:http";
import os from "node:os";
import path from "node:path";
import { Readable } from "node:stream";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { assess, loadCatalog, parseCatalog } from "../src/catalog.mjs";
import { BusyError, Limiter } from "../src/engines.mjs";
import { handler } from "../src/server.mjs";
import { Store, UploadError } from "../src/store.mjs";

const content = Buffer.from("a small model for the tests");
const sha = createHash("sha256").update(content).digest("hex");
const testCatalog = parseCatalog(
  JSON.stringify({
    models: [
      {
        id: "stt-test",
        kind: "stt",
        name: "Test",
        languages: ["multi"],
        license: "MIT",
        source: "https://example.org",
        ram_mb: 100,
        cores: 1,
        files: [{ name: "model.bin", url: "https://example.org/m", sha256: sha, size: content.length }],
      },
      {
        id: "tts-test",
        kind: "tts",
        name: "Voice",
        languages: ["en"],
        gender: "female",
        license: "CC0",
        source: "https://example.org",
        ram_mb: 100,
        cores: 1,
        files: [
          { name: "voice.onnx", url: "https://example.org/v", sha256: sha, size: content.length },
          { name: "voice.onnx.json", url: "https://example.org/j", sha256: sha, size: content.length },
        ],
      },
    ],
  }),
);

/** @param {Buffer} b */
const stream = (b) => Readable.from([b.subarray(0, 5), b.subarray(5)]);

describe("catalog", () => {
  it("is pinned, checked, and has a voice in each language that has a usable one", () => {
    const models = loadCatalog();
    expect(models.filter((m) => m.kind === "stt").length).toBeGreaterThanOrEqual(2);
    const genders = (/** @type {string} */ lang) =>
      models
        .filter((m) => m.kind === "tts" && m.languages.includes(lang))
        .map((v) => v.gender)
        .sort();
    for (const lang of ["en", "fr", "de", "es", "it", "nl", "sv", "uk"])
      expect(genders(lang), lang).toEqual(["female", "male"]);
    for (const lang of ["pt", "da", "nb", "fi", "tr", "ru"]) expect(genders(lang), lang).toEqual(["male"]);
    for (const m of models) {
      expect(m.license).not.toMatch(/\bNC\b|non-commercial|AGPL/i);
      for (const f of m.files) expect(f.url).toMatch(/\/(resolve)\/[0-9a-f]{40}\//);
    }
  });

  it("refuses files that are not pinned to a checksum or come over http", () => {
    const one = (/** @type {object} */ file) =>
      JSON.stringify({
        models: [
          { id: "x", kind: "stt", files: [{ name: "a", url: "https://e/a", sha256: sha, size: 1, ...file }] },
        ],
      });
    expect(() => parseCatalog(one({}))).not.toThrow();
    expect(() => parseCatalog(one({ url: "http://e/a" }))).toThrow(/https/);
    expect(() => parseCatalog(one({ sha256: "abc" }))).toThrow();
    expect(() => parseCatalog(one({ name: "../a" }))).toThrow();
  });

  it("says when a machine is too small, without promising fluent speech", () => {
    const small = loadCatalog().find((m) => m.id === "whisper-small");
    if (!small) throw new Error("missing");
    const big = { arch: "x64", cores: 8, memory_mb: 16000, disk_free_mb: 50000, gpu: false };
    expect(assess(small, big, false)).toEqual({ rating: "suited", reasons: [] });
    const vps = { arch: "x64", cores: 1, memory_mb: 1024, disk_free_mb: 300, gpu: false };
    const r = assess(small, vps, false);
    expect(r.rating).toBe("not_recommended");
    expect(r.reasons).toEqual(expect.arrayContaining(["memory_low", "cpu_few", "disk_low"]));
    // Once installed, disk space is no longer a reason.
    expect(assess(small, { ...big, disk_free_mb: 10 }, true).reasons).not.toContain("disk_low");
    expect(assess(small, { ...big, cores: 3, memory_mb: 2000 }, false).rating).toBe("limited");
  });
});

describe("store", () => {
  /** @type {string} */
  let dir;
  beforeEach(async () => {
    dir = await mkdtemp(path.join(os.tmpdir(), "voice-test-"));
  });
  afterEach(async () => {
    await rm(dir, { recursive: true, force: true });
  });

  it("keeps a file only when its size and checksum match", async () => {
    const store = new Store(dir, testCatalog);
    await expect(
      store.receive("tts-test", "voice.onnx", stream(Buffer.from("something else entirely!!!!"))),
    ).rejects.toThrow(/checksum/);
    await expect(access(path.join(dir, "tts-test", "voice.onnx.part"))).rejects.toThrow();
    await expect(
      store.receive("tts-test", "voice.onnx", stream(Buffer.concat([content, content]))),
    ).rejects.toThrow(/larger/);
    await expect(store.receive("tts-test", "voice.onnx", stream(content.subarray(0, 4)))).rejects.toThrow(
      /incomplete/,
    );
    await expect(store.receive("tts-test", "other", stream(content))).rejects.toBeInstanceOf(UploadError);
    await store.receive("tts-test", "voice.onnx", stream(content));
    expect(await store.installed("tts-test")).toBe(false);
    await store.receive("tts-test", "voice.onnx.json", stream(content));
    expect(await store.installed("tts-test")).toBe(true);
    expect(await readFile(path.join(dir, "tts-test", "voice.onnx"))).toEqual(content);
    await store.remove("tts-test");
    expect(await store.installed("tts-test")).toBe(false);
  });
});

describe("limiter", () => {
  it("runs a few at a time and refuses past its queue", async () => {
    const l = new Limiter(1, 1);
    /** @type {() => void} */
    let release = () => {};
    const first = l.run(() => new Promise((r) => (release = () => r(1))));
    const second = l.run(async () => 2);
    await expect(l.run(async () => 3)).rejects.toBeInstanceOf(BusyError);
    release();
    expect(await Promise.all([first, second])).toEqual([1, 2]);
  });
});

describe("server", () => {
  /** @type {string} */
  let dir;
  /** @type {import("node:http").Server} */
  let server;
  /** @type {string} */
  let base;
  const token = "t".repeat(40);
  const heard = /** @type {{ model: string, bytes: number, language: string | null }[]} */ ([]);

  beforeEach(async () => {
    dir = await mkdtemp(path.join(os.tmpdir(), "voice-test-"));
    const store = new Store(dir, testCatalog);
    const engines = {
      transcribe: async (
        /** @type {string} */ model,
        /** @type {Buffer} */ audio,
        /** @type {string | null} */ language,
      ) => {
        heard.push({ model, bytes: audio.length, language });
        return "hello there";
      },
      speak: async () => Buffer.from("RIFF....WAVE"),
      benchmark: async () => ({ seconds: 1, audio_seconds: 5, factor: 0.2 }),
      unload: () => {},
      loadedModel: () => null,
      busy: () => 0,
    };
    server = createServer(handler({ token, store, engines }));
    await new Promise((r) => server.listen(0, "127.0.0.1", () => r(undefined)));
    const addr = server.address();
    base = `http://127.0.0.1:${typeof addr === "object" && addr ? addr.port : 0}`;
  });
  afterEach(async () => {
    await new Promise((r) => server.close(() => r(undefined)));
    await rm(dir, { recursive: true, force: true });
  });

  const auth = { authorization: `Bearer ${token}` };

  it("answers health without a token and nothing else", async () => {
    expect((await fetch(`${base}/healthz`)).status).toBe(200);
    expect((await fetch(`${base}/v1/status`)).status).toBe(401);
    expect(
      (await fetch(`${base}/v1/status`, { headers: { authorization: `Bearer ${"x".repeat(40)}` } })).status,
    ).toBe(401);
  });

  it("installs from uploads, then transcribes and speaks", async () => {
    const status = await (await fetch(`${base}/v1/status`, { headers: auth })).json();
    expect(status.models.map((/** @type {any} */ m) => [m.id, m.installed])).toEqual([
      ["stt-test", false],
      ["tts-test", false],
    ]);
    expect(status.hardware.cores).toBeGreaterThan(0);
    const transcribe = (/** @type {string} */ q) =>
      fetch(`${base}/v1/transcribe?${q}`, { method: "POST", headers: auth, body: new Uint8Array([1, 2, 3]) });
    expect((await transcribe("model=stt-test")).status).toBe(404);
    const put = await fetch(`${base}/v1/models/stt-test/files/model.bin`, {
      method: "PUT",
      headers: auth,
      body: content,
    });
    expect(await put.json()).toEqual({ installed: true });
    const bad = await fetch(`${base}/v1/models/tts-test/files/voice.onnx`, {
      method: "PUT",
      headers: auth,
      body: Buffer.from("not the model at all, sorry!"),
    });
    expect(bad.status).toBe(422);
    expect((await transcribe("model=stt-test&language=french")).status).toBe(422);
    expect((await transcribe("model=tts-test")).status).toBe(404);
    const heardRes = await transcribe("model=stt-test&language=fr");
    expect(await heardRes.json()).toEqual({ text: "hello there" });
    expect(heard.at(-1)).toEqual({ model: "stt-test", bytes: 3, language: "fr" });
    const speak = await fetch(`${base}/v1/speak`, {
      method: "POST",
      headers: { ...auth, "content-type": "application/json" },
      body: JSON.stringify({ voice: "tts-test", text: "Hello" }),
    });
    expect(speak.status).toBe(404);
    expect(
      (await fetch(`${base}/v1/models/stt-test/benchmark`, { method: "POST", headers: auth })).status,
    ).toBe(200);
    expect((await fetch(`${base}/v1/models/stt-test`, { method: "DELETE", headers: auth })).status).toBe(204);
    expect((await transcribe("model=stt-test")).status).toBe(404);
  });
});
