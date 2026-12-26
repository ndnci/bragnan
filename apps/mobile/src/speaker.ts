/**
 * Reads answers aloud (VO-001): with this phone's own voices in the `system` mode, otherwise with
 * speech from the instance, one group of sentences at a time (the following one is fetched while the
 * current one plays). Anything new, or the microphone, stops it at once.
 */
import { useSyncExternalStore } from "react";
import { createAudioPlayer, type AudioPlayer } from "expo-audio";
import { File, Paths } from "expo-file-system";
import * as Speech from "expo-speech";
import type { Session } from "@bragnan/client";
import { speaks } from "@bragnan/client/interpreter";
import { chunkText } from "@bragnan/client/speech";

interface Voice {
  mode: string;
  session: Session;
  language: string;
  rate: number;
  /** Fails with `NoVoice` rather than being read by a voice of another language. */
  onlyLanguage?: boolean;
}

/** No voice of this phone speaks the language. */
export class NoVoice extends Error {}

let turn = 0;
let speaking = false;
let player: AudioPlayer | null = null;
/** Lets go of the piece being read. */
let silence: (() => void) | null = null;
const listeners = new Set<() => void>();

function set(on: boolean) {
  if (speaking === on) return;
  speaking = on;
  listeners.forEach((l) => l());
}

export function stopSpeaking() {
  turn++;
  void Speech.stop();
  silence?.();
  set(false);
}

/** Reads it whole, then answers true; false when something stopped it or it could not be read. */
export async function say(text: string, voice: Voice): Promise<boolean> {
  stopSpeaking();
  const mine = turn;
  const pieces = chunkText(text);
  if (pieces.length === 0) return true;
  set(true);
  try {
    await (voice.mode === "system" ? withPhone(pieces, voice, mine) : withInstance(pieces, voice, mine));
    return mine === turn;
  } catch (e) {
    // Somebody who only wants an answer read goes on without it; here it has to be said.
    if (voice.onlyLanguage && mine === turn) throw e;
    return false;
  } finally {
    if (mine === turn) set(false);
  }
}

async function withPhone(pieces: string[], { language, rate, onlyLanguage }: Voice, mine: number) {
  if (onlyLanguage) {
    const voices = await Speech.getAvailableVoicesAsync();
    // Some phones list none, and speak all the same.
    if (voices.length > 0 && !voices.some((v) => speaks(v.language, language))) throw new NoVoice();
  }
  for (const piece of pieces) {
    if (mine !== turn) return;
    await new Promise<void>((resolve, reject) => {
      Speech.speak(piece, {
        language,
        rate,
        onDone: () => resolve(),
        onStopped: () => resolve(),
        onError: reject,
      });
    });
  }
}

/** One piece as a sound, in a file that lasts until it was played. */
async function fetched(text: string, { session, language, onlyLanguage }: Voice): Promise<File> {
  const r = await session.fetch(`${session.instance.url}/api/v1/voice/speak`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      text,
      language: onlyLanguage ? language.split("-")[0] : language,
      only_language: onlyLanguage ?? false,
    }),
  });
  if (!r.ok) {
    // The only field it refuses with a language that is one: no voice of the instance speaks it.
    if (onlyLanguage && r.status === 422) throw new NoVoice();
    throw new Error(`speak ${r.status}`);
  }
  const file = new File(Paths.cache, `reply-${Date.now()}-${Math.random().toString(36).slice(2)}.audio`);
  file.write(new Uint8Array(await r.arrayBuffer()));
  return file;
}

const drop = (file: File) => {
  if (file.exists) file.delete();
};

async function withInstance(pieces: string[], voice: Voice, mine: number) {
  let coming: Promise<File> | null = fetched(pieces[0]!, voice);
  for (let i = 0; coming; i++) {
    const file: File = await coming;
    coming = null;
    try {
      if (mine === turn) {
        if (i + 1 < pieces.length) {
          coming = fetched(pieces[i + 1]!, voice);
          // It fails when its turn comes, not before.
          coming.catch(() => undefined);
        }
        await play(file, voice);
      }
    } finally {
      drop(file);
    }
    if (mine !== turn) return void coming?.then(drop, () => undefined);
  }
}

function play(file: File, { mode, rate }: Voice): Promise<void> {
  return new Promise((resolve) => {
    const p = createAudioPlayer(file.uri);
    player = p;
    // The instance's own voice applies the rate itself.
    if (mode === "provider") p.setPlaybackRate(rate);
    const end = () => {
      if (player !== p) return;
      player = null;
      silence = null;
      p.remove();
      resolve();
    };
    silence = end;
    p.addListener("playbackStatusUpdate", (s) => {
      if (s.didJustFinish) end();
    });
    p.play();
  });
}

/** Whether something is being read aloud. */
export function useSpeaking(): boolean {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => speaking,
  );
}
