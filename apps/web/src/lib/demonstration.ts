/**
 * Showing how something is done, for Bragnan to make a skill of it (ADR-0215): the screen is looked at while the person
 * works, a picture is kept when it changed, and what they say is written down. All of it stays in the page until
 * they put it in a message.
 */

import { openMeter, openMicrophone, type Meter } from "./microphone";
import { sizeOf } from "./sight";
import { recorderMime } from "./voice";

/** The longest demonstration, in minutes. */
export const MAX_MINUTES = 10;
/** The pictures that are left to choose from: two on each file of a message. */
export const MAX_MOMENTS = 20;

/** The pictures kept while it lasts: beyond, the ones that are the closest in time to another are let go. */
const KEPT = 60;
/** Beats in a second (public/ticker.js). */
const BEATS = 5;
/** How long a piece of voice is, in seconds: written down as the work goes on. */
const PIECE = 20;
/** Louder than this, somebody speaks: the words of a silence are invented. */
const SPEECH = 0.04;
/** The side of the small picture that two moments are compared by: a word that is written shows in it. */
const SMALL = 96;
/** The places of that picture that change for something to have happened: a pointer that moves changes fewer. */
const PLACES = 12;
/** How long something may move, in seconds, before a picture is taken all the same. */
const RESTLESS = 3;

export interface Moment {
  /** Seconds since the beginning. */
  at: number;
  picture: Blob;
}

export interface Words {
  at: number;
  text: string;
}

export interface Shown {
  moments: Moment[];
  words: Words[];
  /** Pieces of voice that could not be written down. */
  lost: number;
}

/** Whether something happened between two small pictures (red, green, blue, opacity), other than the pointer moving. */
export function differs(before: Uint8ClampedArray | null, now: Uint8ClampedArray): boolean {
  if (!before || before.length !== now.length) return true;
  let places = 0;
  for (let i = 0; i < now.length; i += 4) {
    const by =
      Math.abs(now[i]! - before[i]!) +
      Math.abs(now[i + 1]! - before[i + 1]!) +
      Math.abs(now[i + 2]! - before[i + 2]!);
    if (by > 60 && ++places >= PLACES) return true;
  }
  return false;
}

/** Lets go of the moments that are the closest to the one before, until `max` are left. The first and the last stay. */
export function thin<T extends { at: number }>(moments: readonly T[], max: number): T[] {
  const left = [...moments];
  while (left.length > max && left.length > 2) {
    let least = 1;
    for (let i = 2; i < left.length - 1; i++)
      if (left[i + 1]!.at - left[i - 1]!.at < left[least + 1]!.at - left[least - 1]!.at) least = i;
    left.splice(least, 1);
  }
  return left;
}

/** `1:05`, in every language. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** What was said, with when, a line for each. */
export function told(words: readonly Words[]): string {
  return [...words]
    .sort((a, b) => a.at - b.at)
    .map((w) => ({ at: w.at, text: w.text.trim() }))
    .filter((w) => w.text)
    .map((w) => `${clock(w.at)} ${w.text}`)
    .join("\n");
}

/** Where each picture goes: two on a sheet, one under the other. */
export function pairs<T>(all: readonly T[]): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < all.length; i += 2) out.push(all.slice(i, i + 2));
  return out;
}

const BAR = 34;

/** The files of the message: two pictures on each, with their number and when they were. */
export async function sheets(moments: readonly Moment[], name: (n: number) => string): Promise<File[]> {
  const files: File[] = [];
  let number = 0;
  for (const pair of pairs(moments)) {
    const drawn = await Promise.all(pair.map((m) => createImageBitmap(m.picture)));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(...drawn.map((d) => d.width));
    canvas.height = drawn.reduce((h, d) => h + d.height + BAR, 0);
    const on = canvas.getContext("2d");
    if (!on) throw new Error("no canvas");
    on.fillStyle = "#000";
    on.fillRect(0, 0, canvas.width, canvas.height);
    on.font = "600 20px system-ui, sans-serif";
    on.textBaseline = "middle";
    let y = 0;
    drawn.forEach((d, i) => {
      number += 1;
      on.fillStyle = "#fff";
      on.fillText(`${number}   ${clock(pair[i]!.at)}`, 12, y + BAR / 2);
      on.drawImage(d, 0, y + BAR);
      y += BAR + d.height;
      d.close();
    });
    const blob = await new Promise<Blob | null>((r) => canvas.toBlob(r, "image/jpeg", 0.8));
    if (!blob) throw new Error("no picture");
    files.push(new File([blob], `${name(files.length + 1)}.jpg`, { type: "image/jpeg" }));
  }
  return files;
}

export interface Watching {
  /** Ends it and gives what was shown, once the last words are written down. */
  stop(): Promise<Shown>;
  /** Ends it and forgets everything. */
  drop(): void;
}

interface Hears {
  /** Seconds since the beginning, and the pictures kept so far. */
  onBeat(seconds: number, moments: number): void;
  /** The browser stopped the sharing, or the time is up. */
  onOver(): void;
  /** Writes down a piece of voice; without it, nothing is listened to. */
  write?: (audio: Blob) => Promise<string>;
}

/** Looks at `screen`, which the person just chose, until it is stopped. */
export async function watchWork(screen: MediaStream, hears: Hears): Promise<Watching> {
  const end = new AbortController();
  let microphone: MediaStream | null = null;
  let meter: Meter | null = null;
  const closed = () => {
    end.abort();
    for (const track of [...screen.getTracks(), ...(microphone?.getTracks() ?? [])]) track.stop();
    meter?.close();
  };

  const video = document.createElement("video");
  video.muted = true;
  video.playsInline = true;
  video.srcObject = screen;
  try {
    await video.play();
    if (hears.write) {
      microphone = await openMicrophone();
      meter = openMeter(microphone);
    }
  } catch (e) {
    closed();
    throw e;
  }

  let moments: Moment[] = [];
  const words: Words[] = [];
  let lost = 0;
  const written: Promise<void>[] = [];
  const begun = performance.now();
  const now = () => (performance.now() - begun) / 1000;

  // The voice, by pieces that each can be read alone.
  const mime = recorderMime((m) => MediaRecorder.isTypeSupported(m));
  let piece: { recorder: MediaRecorder; at: number; spoken: boolean } | null = null;
  const listen = () => {
    if (!microphone || !mime || !hears.write) return;
    const write = hears.write;
    const recorder = new MediaRecorder(microphone, { mimeType: mime });
    const mine = { recorder, at: now(), spoken: false };
    const parts: Blob[] = [];
    recorder.ondataavailable = (e) => {
      if (e.data.size > 0) parts.push(e.data);
    };
    written.push(
      new Promise<void>((done) => {
        recorder.onstop = () => {
          if (!mine.spoken || parts.length === 0) return done();
          write(new Blob(parts, { type: mime.split(";")[0] }))
            .then(
              (text) => void words.push({ at: mine.at, text }),
              () => void (lost += 1),
            )
            .finally(done);
        };
      }),
    );
    recorder.start();
    piece = mine;
  };
  const hush = () => {
    if (piece && piece.recorder.state !== "inactive") piece.recorder.stop();
    piece = null;
  };
  listen();

  // The pictures.
  const small = document.createElement("canvas");
  small.width = small.height = SMALL;
  const glance = small.getContext("2d", { willReadFrequently: true });
  const large = document.createElement("canvas");
  const drawing = large.getContext("2d");
  let before: Uint8ClampedArray | null = null;
  let last: Uint8ClampedArray | null = null;
  let moving = 0;
  let busy = false;
  const look = async () => {
    if (busy || !glance || !drawing || !video.videoWidth) return;
    glance.drawImage(video, 0, 0, SMALL, SMALL);
    const seen = glance.getImageData(0, 0, SMALL, SMALL).data;
    // Something that moves is waited for: a page that loads, a window that opens.
    moving = last && differs(last, seen) ? moving + 1 : 0;
    last = seen;
    if ((moving > 0 && moving < RESTLESS) || !differs(before, seen)) return;
    moving = 0;
    busy = true;
    try {
      const { width, height } = sizeOf(video.videoWidth, video.videoHeight);
      large.width = width;
      large.height = height;
      drawing.drawImage(video, 0, 0, width, height);
      const at = now();
      const picture = await new Promise<Blob | null>((r) => large.toBlob(r, "image/jpeg", 0.8));
      if (!picture) return;
      before = seen;
      moments = thin([...moments, { at, picture }], KEPT);
    } finally {
      busy = false;
    }
  };

  const ticker = new Worker(`${process.env.NEXT_PUBLIC_BASE_PATH ?? ""}/ticker.js`);
  end.signal.addEventListener("abort", () => ticker.terminate(), { once: true });
  let beats = 0;
  ticker.onmessage = () => {
    if (end.signal.aborted) return;
    beats += 1;
    if (piece && meter && meter.level() > SPEECH) piece.spoken = true;
    if (piece && now() - piece.at >= PIECE) {
      hush();
      listen();
    }
    if (beats % BEATS !== 0) return;
    void look();
    hears.onBeat(now(), moments.length);
    if (now() >= MAX_MINUTES * 60) hears.onOver();
  };
  screen
    .getVideoTracks()[0]
    ?.addEventListener("ended", () => hears.onOver(), { signal: end.signal, once: true });

  return {
    async stop() {
      hush();
      closed();
      await Promise.all(written);
      return { moments: thin(moments, MAX_MOMENTS), words, lost };
    },
    drop() {
      // Nothing more is sent to be written down.
      if (piece) piece.spoken = false;
      hush();
      closed();
    },
  };
}
