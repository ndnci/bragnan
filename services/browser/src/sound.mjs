// @ts-check
// What is heard in a call (ADR-0222): a sound card that does not exist, where the browser plays, and what it plays,
// cut in parts of about a minute where nobody speaks. Nothing is written anywhere: a part stays in memory until the
// server takes it, once, and there is no microphone.
import { spawn } from "node:child_process";
import { mkdirSync } from "node:fs";
import { connect } from "node:net";

/** 16 bits, one channel: what every engine that writes down speech understands. */
export const RATE = 16_000;
const BYTES = RATE * 2;
/** A part is looked at from this long on for a silence to end it, and ends without one at the longest. */
export const SHORTEST = 45;
export const LONGEST = 75;
/** A silence that ends a part, in seconds. */
const PAUSE = 0.35;
/** Under this, it is the noise of a line, not a voice (of 32,767). */
const QUIET = 350;
/** A part with less sound than this has no word in it. */
const HEARD = 0.4;
/** Sound is looked at by pieces of 50 ms. */
const PIECE = BYTES / 20;
/** What waits to be taken: half an hour. Beyond, the oldest is lost rather than the memory of the browser. */
const KEPT = 30;

/** The loudest moment of a piece. @param {Buffer} piece */
function loudness(piece) {
  let most = 0;
  for (let i = 0; i + 1 < piece.length; i += 2) most = Math.max(most, Math.abs(piece.readInt16LE(i)));
  return most;
}

/** A sound file of what was heard. @param {Buffer} sound */
export function wav(sound) {
  const head = Buffer.alloc(44);
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + sound.length, 4);
  head.write("WAVEfmt ", 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(RATE, 24);
  head.writeUInt32LE(BYTES, 28);
  head.writeUInt16LE(2, 32);
  head.writeUInt16LE(16, 34);
  head.write("data", 36);
  head.writeUInt32LE(sound.length, 40);
  return Buffer.concat([head, sound]);
}

/** @typedef {{ at: number, seconds: number, sound: Buffer }} Part */

/** Cuts what is heard in parts, at a silence when there is one, and leaves out the parts where nobody speaks. */
export class Cutter {
  /** Seconds heard before the part that is being made. */
  #at = 0;
  /** @type {Buffer[]} */
  #pieces = [];
  #rest = Buffer.alloc(0);
  /** Seconds of sound in this part, and of silence at its end. */
  #heard = 0;
  #still = 0;
  /** @type {Part[]} */
  parts = [];
  /** Seconds since somebody was last heard. */
  silence = 0;
  /** Parts nobody took in time. */
  lost = 0;

  /** Seconds listened to so far. */
  get seconds() {
    return this.#at + (this.#pieces.length * PIECE) / BYTES;
  }

  /** @param {Buffer} sound */
  push(sound) {
    const all = this.#rest.length ? Buffer.concat([this.#rest, sound]) : sound;
    let from = 0;
    for (; from + PIECE <= all.length; from += PIECE) this.#piece(all.subarray(from, from + PIECE));
    this.#rest = Buffer.from(all.subarray(from));
  }

  /** @param {Buffer} piece */
  #piece(piece) {
    const lasts = PIECE / BYTES;
    if (loudness(piece) < QUIET) {
      this.#still += lasts;
      this.silence += lasts;
    } else {
      this.#heard += lasts;
      this.#still = 0;
      this.silence = 0;
    }
    this.#pieces.push(piece);
    const length = this.#pieces.length * lasts;
    if ((length >= SHORTEST && this.#still >= PAUSE) || length >= LONGEST) this.end();
  }

  /** Ends the part that is being made. */
  end() {
    const sound = Buffer.concat(this.#pieces);
    const seconds = sound.length / BYTES;
    if (this.#heard >= HEARD) {
      this.parts.push({ at: this.#at, seconds, sound });
      if (this.parts.length > KEPT) {
        this.parts.shift();
        this.lost += 1;
      }
    }
    this.#at += seconds;
    this.#pieces = [];
    this.#heard = 0;
    this.#still = 0;
  }
}

const PLACE = "/tmp/sound";
const SOCKET = `${PLACE}/pulse.sock`;
const PATIENCE = 10_000;

/** @returns {Promise<boolean>} */
function answers() {
  return new Promise((resolve) => {
    const s = connect(SOCKET);
    s.once("connect", () => (s.destroy(), resolve(true)));
    s.once("error", () => resolve(false));
  });
}

/** Starts the sound card; returns what a program is told of it. @returns {Promise<Record<string, string>>} */
export async function startSound() {
  mkdirSync(PLACE, { recursive: true, mode: 0o700 });
  const env = { XDG_RUNTIME_DIR: PLACE, PULSE_SERVER: `unix:${SOCKET}` };
  const card = spawn(
    "pulseaudio",
    [
      "-n",
      "--daemonize=no",
      "--exit-idle-time=-1",
      "--disable-shm=yes",
      "--use-pid-file=no",
      "--log-level=error",
      "-L",
      `module-native-protocol-unix socket=${SOCKET} auth-anonymous=1`,
      "-L",
      `module-null-sink sink_name=call rate=${RATE} channels=1`,
    ],
    { env: { ...process.env, ...env, HOME: PLACE }, stdio: ["ignore", "ignore", "pipe"] },
  );
  let said = "";
  card.stderr.on("data", (d) => (said = (said + d).slice(-1000)));
  let gone = "";
  card.once("error", (e) => (gone = e.message));
  card.once("exit", (code) => (gone = `it stopped (${code})`));
  const until = Date.now() + PATIENCE;
  while (!(await answers())) {
    if (gone) throw new Error(`No sound: ${gone}. ${said}`);
    if (Date.now() > until) throw new Error(`No sound: it did not start in time. ${said}`);
    await new Promise((r) => setTimeout(r, 50));
  }
  return env;
}

/** Listens to what the browser plays. @param {Record<string, string>} env @param {(why: string) => void} deaf */
export function listen(env, deaf) {
  const cutter = new Cutter();
  const ear = spawn(
    "parec",
    ["--device=call.monitor", "--format=s16le", `--rate=${RATE}`, "--channels=1", "--latency-msec=200"],
    { env: { ...process.env, ...env, HOME: PLACE }, stdio: ["ignore", "pipe", "ignore"] },
  );
  ear.stdout.on("data", (d) => cutter.push(d));
  let over = false;
  /** @param {string} why */
  const stopped = (why) => {
    if (!over) deaf(why);
    over = true;
  };
  ear.once("error", (e) => stopped(e.message));
  ear.once("exit", (code) => stopped(`it stopped (${code})`));
  return {
    cutter,
    stop() {
      if (over) return;
      over = true;
      ear.kill();
      cutter.end();
    },
  };
}
