/**
 * Reads answers aloud (VO-001): with the browser's own voices in the `system` mode, otherwise
 * with speech from the server, one sentence group at a time (the next is fetched while the
 * current one plays). Anything new, the microphone or a key typed stops it at once.
 */

import { useSyncExternalStore } from "react";
import { ApiError } from "@bragnan/sdk";
import { speakText } from "./api";
import { speaks } from "@bragnan/client/interpreter";
import { chunkText } from "@bragnan/client/speech";
import { pickSystemVoice } from "./voice";

export interface SpeakOptions {
  mode: "system" | "local" | "provider";
  /** BCP 47 language of the text, such as `fr` or `en-GB`. */
  lang: string;
  rate: number;
  /** System mode: the browser voice's name. */
  voice?: string | null;
  /** Fails with `NoVoice` rather than being read by a voice of another language. */
  onlyLang?: boolean;
  /** Called when everything was read (not when stopped). */
  onEnd?: () => void;
  onError?: (e: unknown) => void;
}

/** The server has no voice, or it does not answer. */
const mute = (e: unknown) => e instanceof ApiError && e.status === 503;

/** No voice of this device speaks the language. */
export class NoVoice extends Error {}

class Speaker {
  private generation = 0;
  private audio: HTMLAudioElement | null = null;
  private abort: AbortController | null = null;
  private listeners = new Set<() => void>();
  speaking = false;

  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  };

  private set(on: boolean) {
    if (this.speaking === on) return;
    this.speaking = on;
    for (const fn of this.listeners) fn();
  }

  stop() {
    this.generation++;
    this.abort?.abort();
    this.abort = null;
    if (typeof window !== "undefined" && "speechSynthesis" in window) window.speechSynthesis.cancel();
    if (this.audio) {
      this.audio.pause();
      this.audio = null;
    }
    this.set(false);
  }

  async speak(text: string, opts: SpeakOptions) {
    this.stop();
    const generation = ++this.generation;
    const chunks = chunkText(text);
    if (chunks.length === 0) return;
    this.set(true);
    try {
      if (opts.mode === "system") await this.withBrowser(chunks, opts, generation);
      else {
        let heard = false;
        await this.withServer(chunks, opts, generation, () => (heard = true)).catch(async (e: unknown) => {
          if (heard || !mute(e) || !("speechSynthesis" in window)) throw e;
          // This device reads instead, with a voice of its own: who chose the server sends nothing elsewhere.
          await this.withBrowser(chunks, { ...opts, voice: null }, generation, true).catch(() => {
            throw e;
          });
        });
      }
      if (generation === this.generation) {
        this.set(false);
        opts.onEnd?.();
      }
    } catch (e) {
      if (generation === this.generation) {
        this.set(false);
        if (!(e instanceof DOMException && e.name === "AbortError")) opts.onError?.(e);
      }
    }
  }

  private async withBrowser(chunks: string[], opts: SpeakOptions, generation: number, here = false) {
    if (!("speechSynthesis" in window)) throw new Error("unsupported");
    const synth = window.speechSynthesis;
    const all = synth.getVoices();
    const near = here ? all.filter((v) => v.localService) : all;
    const of = opts.onlyLang ? near.filter((v) => speaks(v.lang, opts.lang)) : near;
    // A browser that has not listed its voices yet says nothing of them.
    if ((here || all.length > 0) && of.length === 0) throw new NoVoice();
    const chosen = of.some((v) => v.name === opts.voice) ? opts.voice : null;
    const voice = pickSystemVoice(of, opts.lang, chosen);
    for (const chunk of chunks) {
      if (generation !== this.generation) return;
      const u = new SpeechSynthesisUtterance(chunk);
      u.lang = voice?.lang ?? opts.lang;
      if (voice) u.voice = voice;
      u.rate = opts.rate;
      await new Promise<void>((resolve) => {
        u.onend = () => resolve();
        u.onerror = () => resolve();
        synth.speak(u);
      });
    }
  }

  private async withServer(chunks: string[], opts: SpeakOptions, generation: number, onHeard: () => void) {
    const abort = new AbortController();
    this.abort = abort;
    const lang = opts.lang.split(/[-_]/)[0];
    const piece = (i: number) =>
      speakText(chunks[i] ?? "", { language: lang, onlyLanguage: opts.onlyLang, signal: abort.signal });
    let next: Promise<Blob> | null = piece(0);
    for (let i = 0; i < chunks.length && next; i++) {
      const blob = await next;
      if (generation !== this.generation) return;
      onHeard();
      next = i + 1 < chunks.length ? piece(i + 1) : null;
      // Keep the next fetch from failing unobserved while this piece plays.
      next?.catch(() => undefined);
      const url = URL.createObjectURL(blob);
      try {
        const audio = new Audio(url);
        // The instance's voice applies the rate itself; providers' speech is sped up here.
        audio.playbackRate = opts.mode === "provider" ? opts.rate : 1;
        this.audio = audio;
        await new Promise<void>((resolve, reject) => {
          audio.onended = () => resolve();
          audio.onerror = () => reject(new Error("playback"));
          audio.onpause = () => resolve();
          audio.play().catch(reject);
        });
      } finally {
        URL.revokeObjectURL(url);
      }
    }
  }
}

export const speaker = new Speaker();

/** Whether something is being read aloud. */
export function useSpeaking(): boolean {
  return useSyncExternalStore(
    speaker.subscribe,
    () => speaker.speaking,
    () => false,
  );
}
