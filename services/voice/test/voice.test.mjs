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
import { voiceAt, whoSaid } from "../src/turns.mjs";
import { samples } from "../src/wav.mjs";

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
      {
        id: "who-test",
        kind: "who",
        name: "Voices apart",
        languages: ["multi"],
        license: "MIT",
        source: "https://example.org",
        ram_mb: 100,
        cores: 1,
        files: [{ name: "voices.onnx", url: "https://example.org/w", sha256: sha, size: content.length }],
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
    // The two files that src/engines.mjs gives to src/who.mjs.
    const who = models.filter((m) => m.kind === "who");
    expect(who.map((m) => m.files.map((f) => f.name))).toEqual([["segments.onnx", "voices.onnx"]]);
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
    const patient = new Limiter(1, 8);
    const under = patient.run(() => new Promise((r) => setTimeout(() => r(1), 20)));
    // Something to look at does not stand in line.
    await expect(patient.run(async () => 2, false)).rejects.toBeInstanceOf(BusyError);
    await under;
    expect(await patient.run(async () => 2, false)).toBe(2);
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
      whoSaid: async (/** @type {string} */ model, /** @type {string} */ voices) => ({
        said: [{ from: 0, to: 1, text: `${model} with ${voices}`, voice: 0 }],
        voices: [[1, 0]],
      }),
      voices: async () => ({ turns: [{ from: 0, to: 1, voice: 0 }], voices: [[1, 0]] }),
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
      ["who-test", false],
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
    // Who speaks: only with its own model, and never measured.
    const who = (/** @type {string} */ q) =>
      fetch(`${base}/v1/voices?${q}`, { method: "POST", headers: auth, body: new Uint8Array([1, 2, 3]) });
    expect((await transcribe("model=stt-test&voices=who-test")).status).toBe(404);
    expect((await who("model=who-test")).status).toBe(404);
    await fetch(`${base}/v1/models/who-test/files/voices.onnx`, {
      method: "PUT",
      headers: auth,
      body: content,
    });
    expect((await transcribe("model=stt-test&voices=stt-test")).status).toBe(404);
    expect((await (await transcribe("model=stt-test&voices=who-test")).json()).said[0].text).toBe(
      "stt-test with who-test",
    );
    expect((await (await who("model=who-test")).json()).turns).toEqual([{ from: 0, to: 1, voice: 0 }]);
    expect(
      (await fetch(`${base}/v1/models/who-test/benchmark`, { method: "POST", headers: auth })).status,
    ).toBe(422);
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

describe("who speaks", () => {
  const turns = [
    { from: 0, to: 4, voice: 0 },
    { from: 4.2, to: 9, voice: 1 },
    { from: 8.5, to: 12, voice: 0 },
  ];

  it("gives a moment to the voice heard most in it, else to the nearest", () => {
    expect(voiceAt(turns, 3, 6)).toBe(1);
    expect(voiceAt(turns, 8, 11)).toBe(0);
    expect(voiceAt(turns, 13, 14)).toBe(0);
    expect(voiceAt([], 0, 3)).toBeNull();
  });

  it("joins the pieces that one voice says, and keeps the spaces of the text", () => {
    const pieces = [
      { start: 0, end: 2, text: " Shall we" },
      { start: 2, end: 4, text: " begin?" },
      { start: 4, end: 4.1, text: " " },
      { start: 4.2, end: 6, text: " Yes," },
      { start: 6, end: 8, text: " let us." },
      { start: 9.2, end: 12, text: " Good." },
    ];
    expect(whoSaid(pieces, turns)).toEqual([
      { from: 0, to: 4, text: "Shall we begin?", voice: 0 },
      { from: 4.2, to: 8, text: "Yes, let us.", voice: 1 },
      { from: 9.2, to: 12, text: "Good.", voice: 0 },
    ]);
    const chinese = [
      { start: 0, end: 1, text: "开始" },
      { start: 1, end: 2, text: "吧" },
    ];
    expect(whoSaid(chinese, turns).map((s) => s.text)).toEqual(["开始吧"]);
  });

  it("reads the sound of a file whose header says no size", () => {
    const head = Buffer.alloc(36);
    head.write("RIFF", 0, "latin1");
    head.writeUInt32LE(0xffffffff, 4);
    head.write("WAVEfmt ", 8, "latin1");
    head.writeUInt32LE(16, 16);
    const data = Buffer.from("data\xff\xff\xff\xff", "latin1");
    const sound = Buffer.from(new Int16Array([0, 16_384, -32_768]).buffer);
    expect([...samples(Buffer.concat([head, data, sound]))]).toEqual([0, 0.5, -1]);
    expect(() => samples(Buffer.from("nothing of the kind"))).toThrow(/WAV/);
  });
});
