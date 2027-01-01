// @ts-check
// Speech to text with whisper.cpp or Parakeet and text to speech with Piper (ADR-0031, ADR-0287). The speech model is
// loaded on first use (a program of its own) and unloaded after a quiet while;
// Piper starts for each answer. Work runs a few at a time and the rest wait in a short queue.
// Audio is handled in a private temporary directory and removed straight after.

import { fork, spawn } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { pieces, written } from "./pieces.mjs";
import { PIECE, whoSaid } from "./turns.mjs";
import { samples, wavOf } from "./wav.mjs";

/** @typedef {import("./turns.mjs").Turn} Turn */
/** @typedef {import("./turns.mjs").Said} Said */
/** @typedef {import("./store.mjs").Store} Store */

export class BusyError extends Error {}

/** The longest a piece of a recording may take, in milliseconds: it is half a minute of speech at most. */
const PIECE_MS = 120_000;
/** A model nobody uses gives its memory back after this long. */
const IDLE_MS = 300_000;

/**
 * What a speech model says of a piece.
 * @typedef {{ text: string, segments: { start: number, end: number, text: string }[] }} Heard
 * @typedef {(sound: Float32Array, language: string | null, timed: boolean) => Promise<Heard>} Hear
 */

/** A small counting lock with a bounded queue. */
export class Limiter {
  /** @param {number} running @param {number} waiting */
  constructor(running, waiting) {
    this.max = running;
    this.maxWaiting = waiting;
    this.active = 0;
    /** @type {(() => void)[]} */
    this.queue = [];
  }

  /**
   * @template T
   * @param {() => Promise<T>} job
   * @param {boolean} [waits] false: refused at once when others are served
   * @returns {Promise<T>}
   */
  async run(job, waits = true) {
    if (this.active >= this.max) {
      if (!waits || this.queue.length >= this.maxWaiting) throw new BusyError("busy");
      await new Promise((resolve) => this.queue.push(() => resolve(undefined)));
    }
    this.active += 1;
    try {
      return await job();
    } finally {
      this.active -= 1;
      this.queue.shift()?.();
    }
  }
}

/**
 * Runs a program with input on stdin; resolves with its stdout, rejects on failure or timeout.
 * @param {string} cmd @param {string[]} args @param {Buffer | string} input @param {number} timeoutMs
 * @returns {Promise<Buffer>}
 */
export function run(cmd, args, input, timeoutMs) {
  return new Promise((resolve, reject) => {
    const child = spawn(cmd, args, { stdio: ["pipe", "pipe", "pipe"] });
    /** @type {Buffer[]} */
    const out = [];
    let errText = "";
    const timer = setTimeout(() => child.kill("SIGKILL"), timeoutMs);
    child.stdout.on("data", (d) => out.push(d));
    child.stderr.on("data", (d) => {
      if (errText.length < 2000) errText += d.toString();
    });
    child.on("error", (e) => {
      clearTimeout(timer);
      reject(e);
    });
    child.on("close", (code, signal) => {
      clearTimeout(timer);
      if (code === 0) resolve(Buffer.concat(out));
      else
        reject(new Error(`${path.basename(cmd)} failed (${signal ?? code}): ${errText.trim().slice(-300)}`));
    });
    child.stdin.on("error", () => {});
    child.stdin.end(input);
  });
}

async function freePort() {
  return new Promise((resolve, reject) => {
    const s = createServer();
    s.once("error", reject);
    s.listen(0, "127.0.0.1", () => {
      const addr = s.address();
      const port = typeof addr === "object" && addr ? addr.port : 0;
      s.close(() => resolve(port));
    });
  });
}

/** The longest a speech model may take to be ready, in milliseconds. */
const LOADS_MS = 120_000;

/** @param {number} ms */
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export class Engines {
  /**
   * @param {Store} store
   * @param {{ ffmpeg?: string, whisper?: string, piper?: string, sherpa?: string, idleMs?: number, threads?: number,
   *   running?: number, waiting?: number }} [opts]
   */
  constructor(store, opts = {}) {
    this.store = store;
    this.ffmpeg = opts.ffmpeg ?? "ffmpeg";
    this.whisper = opts.whisper ?? "whisper-server";
    this.piper = opts.piper ?? "piper";
    this.sherpa = opts.sherpa ?? "sherpa-onnx-node";
    this.idleMs = opts.idleMs ?? IDLE_MS;
    this.threads = opts.threads ?? Math.max(1, Math.min(8, os.availableParallelism()));
    this.limiter = new Limiter(opts.running ?? 1, opts.waiting ?? 8);
    /** @type {{ id: string, hear: Hear, child: import("node:child_process").ChildProcess } | null} */
    this.loaded = null;
    /** @type {NodeJS.Timeout | null} */
    this.idle = null;
  }

  /** The speech model held in memory, if any. */
  loadedModel() {
    return this.loaded?.id ?? null;
  }

  busy() {
    return this.limiter.active + this.limiter.queue.length;
  }

  /** The speech model, loaded if it is not. @param {string} id @returns {Promise<Hear>} */
  async #model(id) {
    if (this.loaded?.id === id) return this.loaded.hear;
    this.unload();
    const { child, ready } =
      this.store.model(id)?.engine === "parakeet" ? this.#parakeet(id) : await this.#whisper(id);
    /** @type {Hear} */
    const hear = async (...asked) => (await ready)(...asked);
    const entry = { id, hear, child };
    this.loaded = entry;
    child.on("exit", () => {
      if (this.loaded === entry) this.loaded = null;
    });
    try {
      await ready;
    } catch (e) {
      if (this.loaded === entry) this.unload();
      throw e;
    }
    return hear;
  }

  /** whisper.cpp, as a server on the loopback. @param {string} id */
  async #whisper(id) {
    const port = await freePort();
    const child = spawn(
      this.whisper,
      [
        "--model",
        this.store.path(id, "model.bin"),
        "--host",
        "127.0.0.1",
        "--port",
        String(port),
        "--threads",
        String(this.threads),
        "--no-timestamps",
      ],
      { stdio: ["ignore", "ignore", "ignore"] },
    );
    /** @type {Hear} */
    const hear = async (sound, language, timed) => {
      const form = new FormData();
      form.set("file", new Blob([new Uint8Array(wavOf(sound))], { type: "audio/wav" }), "audio.wav");
      form.set("response_format", timed ? "verbose_json" : "json");
      form.set("temperature", "0");
      form.set("language", language ?? "auto");
      if (timed) {
        // Pieces of a few words, never cut in the middle of one.
        form.set("no_timestamps", "false");
        form.set("split_on_word", "true");
        form.set("max_len", String(PIECE));
      }
      const res = await fetch(`http://127.0.0.1:${port}/inference`, {
        method: "POST",
        body: form,
        signal: AbortSignal.timeout(PIECE_MS),
      });
      if (!res.ok) throw new Error(`speech model answered ${res.status}`);
      const said = /** @type {any} */ (await res.json());
      return { text: String(said.text ?? ""), segments: said.segments ?? [] };
    };
    const ready = (async () => {
      const deadline = Date.now() + LOADS_MS;
      while (Date.now() < deadline) {
        if (child.exitCode !== null || child.signalCode !== null)
          throw new Error("the speech model could not start");
        try {
          if ((await fetch(`http://127.0.0.1:${port}/health`)).ok) return hear;
        } catch {
          // Not listening yet.
        }
        await sleep(250);
      }
      throw new Error("the speech model took too long to load");
    })();
    return { child, ready };
  }

  /** Parakeet, held by a program that is asked by messages. @param {string} id */
  #parakeet(id) {
    const child = fork(
      fileURLToPath(new URL("./hear.mjs", import.meta.url)),
      [this.sherpa, this.store.path(id), String(this.threads)],
      { serialization: "advanced", stdio: ["ignore", "ignore", "inherit", "ipc"] },
    );
    let asked = 0;
    /** @type {Map<number, { resolve: (said: Heard) => void, reject: (e: Error) => void }>} */
    const waiting = new Map();
    const gone = () => {
      for (const { reject } of waiting.values()) reject(new Error("the speech model stopped"));
      waiting.clear();
    };
    /** @type {Hear} */
    const hear = (sound) =>
      new Promise((resolve, reject) => {
        const id = ++asked;
        // Past its time it is not coming back: stopped, and started again for what follows.
        const late = setTimeout(() => child.kill("SIGKILL"), PIECE_MS);
        const over = () => {
          clearTimeout(late);
          waiting.delete(id);
        };
        waiting.set(id, {
          resolve: (said) => (over(), resolve(said)),
          reject: (e) => (over(), reject(e)),
        });
        child.send({ id, sound }, (e) => e && waiting.get(id)?.reject(e));
      });
    /** @type {Promise<Hear>} */
    const ready = new Promise((resolve, reject) => {
      const late = setTimeout(() => {
        child.kill("SIGKILL");
        reject(new Error("the speech model took too long to load"));
      }, LOADS_MS);
      const over = () => clearTimeout(late);
      child.on("message", (/** @type {any} */ m) => {
        if (m.ready) return (over(), resolve(hear));
        const one = waiting.get(m.id);
        if (m.error) one?.reject(new Error(m.error));
        else one?.resolve({ text: m.text, segments: m.segments });
      });
      child.on("exit", () => {
        over();
        gone();
        reject(new Error("the speech model could not start"));
      });
      child.on("error", (e) => (over(), reject(e)));
    });
    // Asked for by nobody any more: its failure is not an accident of the service.
    ready.catch(() => {});
    return { child, ready };
  }

  #touch() {
    if (this.idle) clearTimeout(this.idle);
    this.idle = setTimeout(() => this.unload(), this.idleMs);
    this.idle.unref();
  }

  /** Frees the speech model's memory. */
  unload() {
    if (this.idle) clearTimeout(this.idle);
    this.idle = null;
    const l = this.loaded;
    this.loaded = null;
    l?.child.kill("SIGTERM");
  }

  /**
   * 16 kHz mono PCM, at most ten minutes. From a file: the index of a phone's recording (M4A) is often at
   * its end, which cannot be read from a pipe.
   * @param {Buffer} audio any format ffmpeg reads
   * @returns {Promise<Buffer>} a WAV file
   */
  async #pcm(audio) {
    const dir = await mkdtemp(path.join(os.tmpdir(), "voice-"));
    try {
      const file = path.join(dir, "recording");
      await writeFile(file, audio);
      return await run(
        this.ffmpeg,
        [
          "-nostdin",
          "-hide_banner",
          "-loglevel",
          "error",
          "-i",
          file,
          "-t",
          "600",
          "-ar",
          "16000",
          "-ac",
          "1",
          "-c:a",
          "pcm_s16le",
          "-f",
          "wav",
          "pipe:1",
        ],
        "",
        60_000,
      );
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  }

  /**
   * What is said, piece by piece: a long recording is never one long wait, and a piece that fails is tried in halves.
   * @param {string} model
   * @param {Buffer} wav
   * @param {string | null} language
   * @param {boolean} timed with the moment of each group of words
   * @returns {Promise<Heard>}
   */
  async #written(model, wav, language, timed) {
    /** @type {Heard} */
    const all = { text: "", segments: [] };
    for (const piece of pieces(samples(wav))) {
      const said = await written(piece, async ({ at, sound }) => {
        const hear = await this.#model(model);
        this.#touch();
        const heard = await hear(sound, language, timed);
        this.#touch();
        return { at, ...heard };
      });
      for (const { at, text, segments } of said) {
        all.text += ` ${text.trim()}`;
        for (const s of segments) {
          all.segments.push({ ...s, start: at + (Number(s.start) || 0), end: at + (Number(s.end) || 0) });
        }
      }
    }
    return all;
  }

  /**
   * Who speaks when, and a print of each voice.
   * @param {string} id
   * @param {Buffer} wav
   * @returns {Promise<{ turns: Turn[], voices: number[][] }>}
   */
  async #who(id, wav) {
    const said = await run(
      process.execPath,
      [
        fileURLToPath(new URL("./who.mjs", import.meta.url)),
        this.sherpa,
        this.store.path(id, "segments.onnx"),
        this.store.path(id, "voices.onnx"),
        String(this.threads),
      ],
      wav,
      180_000,
    );
    return JSON.parse(said.toString("utf8"));
  }

  /**
   * @param {string} model
   * @param {Buffer} audio any format ffmpeg reads
   * @param {string | null} language
   * @param {boolean} [preview] only something to look at while the person speaks: it never waits in line
   * @returns {Promise<string>}
   */
  transcribe(model, audio, language, preview = false) {
    return this.limiter.run(async () => {
      const body = await this.#written(model, await this.#pcm(audio), language, false);
      return body.text.replace(/\s+/g, " ").trim();
    }, !preview);
  }

  /**
   * What is said in a recording, and by which voice (ADR-0226).
   * @param {string} model
   * @param {string} voices the model that tells voices apart
   * @param {Buffer} audio any format ffmpeg reads
   * @param {string | null} language
   * @returns {Promise<{ said: Said[], voices: number[][] }>}
   */
  whoSaid(model, voices, audio, language) {
    return this.limiter.run(async () => {
      const wav = await this.#pcm(audio);
      const who = await this.#who(voices, wav);
      const body = await this.#written(model, wav, language, true);
      return { said: whoSaid(body.segments, who.turns), voices: who.voices };
    });
  }

  /**
   * Who speaks when, for words that are written down elsewhere.
   * @param {string} voices
   * @param {Buffer} audio any format ffmpeg reads
   */
  voices(voices, audio) {
    return this.limiter.run(async () => this.#who(voices, await this.#pcm(audio)));
  }

  /**
   * @param {string} voice
   * @param {string} text
   * @param {number} rate 0.5 to 2
   * @returns {Promise<Buffer>} a WAV file
   */
  speak(voice, text, rate) {
    return this.limiter.run(async () => {
      const dir = await mkdtemp(path.join(os.tmpdir(), "voice-"));
      try {
        const out = path.join(dir, "speech.wav");
        // One line: Piper speaks each input line on its own.
        const line = text.replace(/\s+/g, " ").trim();
        await writeFile(path.join(dir, "in.txt"), line);
        await run(
          this.piper,
          [
            "--model",
            this.store.path(voice, "voice.onnx"),
            "--config",
            this.store.path(voice, "voice.onnx.json"),
            "--output_file",
            out,
            "--length_scale",
            (1 / rate).toFixed(3),
            "--quiet",
          ],
          `${line}\n`,
          90_000,
        );
        return await readFile(out);
      } finally {
        await rm(dir, { recursive: true, force: true });
      }
    });
  }

  /**
   * A short measure on this machine: seconds of work for each second of speech.
   * @param {string} id
   * @param {"stt" | "tts"} kind
   */
  async benchmark(id, kind) {
    // Loading is not part of the measure.
    if (kind === "stt") await this.limiter.run(() => this.#model(id));
    const started = performance.now();
    let audioSeconds = 5;
    if (kind === "stt") {
      const tone = await run(
        this.ffmpeg,
        [
          "-nostdin",
          "-hide_banner",
          "-loglevel",
          "error",
          "-f",
          "lavfi",
          "-i",
          "sine=frequency=440:duration=5",
          "-f",
          "wav",
          "pipe:1",
        ],
        "",
        30_000,
      );
      await this.transcribe(id, tone, "en");
    } else {
      const wav = await this.speak(id, "This is a short test of the voice on this machine.", 1);
      // 16-bit mono: the rate is in the header.
      const sampleRate = wav.length > 28 ? wav.readUInt32LE(24) : 22050;
      audioSeconds = Math.max(0.1, (wav.length - 44) / 2 / sampleRate);
    }
    const seconds = (performance.now() - started) / 1000;
    return {
      seconds: Number(seconds.toFixed(2)),
      audio_seconds: Number(audioSeconds.toFixed(2)),
      factor: Number((seconds / audioSeconds).toFixed(2)),
    };
  }
}
