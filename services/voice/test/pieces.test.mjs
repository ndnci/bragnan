// @ts-check
import { chmod, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Engines } from "../src/engines.mjs";
import { LONGEST, pieces, written } from "../src/pieces.mjs";
import { segmentsOf } from "../src/turns.mjs";
import { samples, wavOf } from "../src/wav.mjs";

const RATE = 16_000;

/** Somebody who speaks for this many seconds, and is silent for half a second around each of these moments. */
const speech = (/** @type {number} */ seconds, /** @type {number[]} */ pauses = []) =>
  Float32Array.from({ length: seconds * RATE }, (_, i) =>
    pauses.some((p) => Math.abs(i / RATE - p) < 0.25) ? 0 : i % 2 ? 0.5 : -0.5,
  );

describe("a long recording", () => {
  it("is cut where nobody speaks", () => {
    const cut = pieces(speech(60, [5, 18, 21, 40]));
    // The first pause it finds long enough after 14 seconds, each time.
    expect(cut.map((p) => Math.round(p.at))).toEqual([0, 18, 40]);
    expect(cut.reduce((n, p) => n + p.sound.length, 0)).toBe(60 * RATE);
  });

  it("is cut all the same when nobody stops speaking", () => {
    const cut = pieces(speech(50));
    expect(cut.every((p) => p.sound.length <= LONGEST * RATE)).toBe(true);
    expect(cut.reduce((n, p) => n + p.sound.length, 0)).toBe(50 * RATE);
    expect(pieces(speech(3))).toHaveLength(1);
  });

  it("tries a piece that fails once more, in halves, and only when it is long", async () => {
    const asked = /** @type {number[]} */ ([]);
    const most = (/** @type {number} */ seconds) => async (/** @type {{ sound: Float32Array }} */ p) => {
      asked.push(Math.round(p.sound.length / RATE));
      if (p.sound.length > seconds * RATE) throw new Error("too long for this machine");
      return "words";
    };
    expect(await written({ at: 0, sound: speech(20) }, most(12))).toEqual(["words", "words"]);
    expect(asked[0]).toBe(20);
    expect(asked).toHaveLength(3);
    await expect(written({ at: 0, sound: speech(20) }, most(1))).rejects.toThrow(/too long/);
    asked.length = 0;
    await expect(written({ at: 0, sound: speech(5) }, most(1))).rejects.toThrow(/too long/);
    expect(asked).toHaveLength(1);
  });

  it("goes from a sound to a file and back", () => {
    const sound = Float32Array.of(0, 0.5, -1, 0.25);
    expect([...samples(wavOf(sound))]).toEqual([...sound]);
  });

  it("groups the tokens of a model in a few words, each with its moment", () => {
    const tokens = [" Shall", " we", " be", "gin", "?", " Yes", ".", " Good"];
    const at = [0, 0.4, 0.8, 1, 1.1, 3, 3.2, 3.6];
    expect(segmentsOf(tokens, at, 5)).toEqual([
      { start: 0, end: 1.6, text: " Shall we begin?" },
      { start: 3, end: 4.1, text: " Yes. Good" },
    ]);
  });
});

describe("a model held by its own program", () => {
  /** @type {string} */
  let dir;
  beforeEach(async () => {
    dir = await mkdtemp(path.join(os.tmpdir(), "voice-test-"));
    // A library whose model counts the seconds it hears, and is stopped by a sound that is too loud.
    await writeFile(
      path.join(dir, "library.cjs"),
      `exports.OfflineRecognizer = class {
        createStream() { return { acceptWaveform({ samples }) { this.samples = samples; } }; }
        decode(s) { if (s.samples[1] > 0.9) process.exit(3); }
        getResult(s) {
          return { text: Math.round(s.samples.length / 16000) + "s", tokens: [" said"], timestamps: [1] };
        }
      };`,
    );
    await mkdir(path.join(dir, "models"));
  });
  afterEach(() => rm(dir, { recursive: true, force: true }));

  /** An ffmpeg that gives this sound, whatever it is asked. */
  const engines = async (/** @type {Float32Array} */ sound) => {
    await writeFile(path.join(dir, "sound.wav"), wavOf(sound));
    const ffmpeg = path.join(dir, "ffmpeg");
    await writeFile(ffmpeg, `#!/bin/sh\ncat "${dir}/sound.wav"\n`);
    await chmod(ffmpeg, 0o755);
    const store = /** @type {any} */ ({
      model: () => ({ engine: "parakeet" }),
      path: (/** @type {string} */ id, /** @type {string} */ file = "") => path.join(dir, "models", id, file),
    });
    return new Engines(store, { ffmpeg, sherpa: path.join(dir, "library.cjs"), threads: 1 });
  };

  it("writes a long recording down piece by piece, and gives its memory back", async () => {
    const e = await engines(speech(38, [16]));
    expect(await e.transcribe("ear", Buffer.from("any"), null)).toBe("16s 22s");
    expect(e.loadedModel()).toBe("ear");
    e.unload();
    expect(e.loadedModel()).toBeNull();
  });

  it("says that it stopped, and starts again for the next one", async () => {
    const loud = await engines(Float32Array.from({ length: 5 * RATE }, () => 0.95));
    await expect(loud.transcribe("ear", Buffer.from("any"), null)).rejects.toThrow(/stopped/);
    await writeFile(path.join(dir, "sound.wav"), wavOf(speech(5)));
    expect(await loud.transcribe("ear", Buffer.from("any"), null)).toBe("5s");
    loud.unload();
  });
});
