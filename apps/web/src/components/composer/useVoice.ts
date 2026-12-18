"use client";

import { useTranslations } from "next-intl";
import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { transcribeAudio, useVoiceSettings } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import {
  canMeterRecognition,
  MicrophoneError,
  openMeter,
  openMicrophone,
  type Meter,
} from "@/lib/microphone";
import { record, type Recording } from "@/lib/recorder";
import { speaker } from "@/lib/speaker";
import { useUi } from "@/lib/store";

/** Minimal typing for the Web Speech API (not in lib.dom for all engines). */
interface SpeechRecognitionLike {
  lang: string;
  interimResults: boolean;
  continuous: boolean;
  onstart: (() => void) | null;
  onresult:
    ((e: { results: ArrayLike<ArrayLike<{ transcript: string }> & { isFinal: boolean }> }) => void) | null;
  onend: (() => void) | null;
  onerror: ((e: { error?: string }) => void) | null;
  start(): void;
  stop(): void;
  abort(): void;
}

function speechRecognitionCtor(): (new () => SpeechRecognitionLike) | null {
  if (typeof window === "undefined") return null;
  const w = window as unknown as Record<string, unknown>;
  return (w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null) as
    (new () => SpeechRecognitionLike) | null;
}

/** `starting`: waiting for the microphone, or for the person to allow it. */
export type VoicePhase = "idle" | "starting" | "listening" | "transcribing";

export interface Voice {
  phase: VoicePhase;
  /** Words understood so far (the browser's recognition only). */
  interim: string;
  /** Something to tell the person: privacy, an error, nothing heard. */
  note: string | null;
  /** The microphone's level, read by the waves at each frame; null when it cannot be read. */
  meter: RefObject<Meter | null>;
  start: () => void;
  /** Stops listening and keeps what was said. */
  finish: () => void;
  /** Stops and drops what was said. */
  cancel: () => void;
}

/**
 * Voice input (VO-001): the browser's own recognition in the `system` mode, otherwise a recording
 * turned into text on the server. One session at a time; whatever ends it, the microphone is
 * released, and what a cancelled session still answers is ignored.
 */
export function useVoice(locale: string, onHeard: (said: string) => void): Voice {
  const t = useTranslations("composer");
  const tc = useTranslations();
  const [phase, setPhase] = useState<VoicePhase>("idle");
  const [interim, setInterim] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const setPresence = useUi((s) => s.setPresence);
  const settings = useVoiceSettings();
  const mode = settings.data?.mode ?? "system";

  const session = useRef(0);
  const active = useRef(false);
  const recognition = useRef<SpeechRecognitionLike | null>(null);
  const recording = useRef<Recording | null>(null);
  const meter = useRef<Meter | null>(null);
  /** The microphone opened beside the browser's recognition, only to read its level. */
  const beside = useRef<MediaStream | null>(null);
  const heard = useRef(onHeard);
  useEffect(() => {
    heard.current = onHeard;
  });

  const release = useCallback(() => {
    meter.current?.close();
    meter.current = null;
    for (const track of beside.current?.getTracks() ?? []) track.stop();
    beside.current = null;
  }, []);

  /** Ends session `id` (nothing when it already ended), with what was said or a note. */
  const end = useCallback(
    (id: number, said: string | null, why: string | null) => {
      if (id !== session.current || !active.current) return;
      session.current++;
      active.current = false;
      recognition.current = null;
      recording.current = null;
      release();
      setPhase("idle");
      setInterim("");
      setPresence("idle");
      if (why) setNote(why);
      if (said) heard.current(said);
    },
    [release, setPresence],
  );

  // The browser's own recognition (system mode).
  const listenWithBrowser = useCallback(
    (id: number) => {
      const Ctor = speechRecognitionCtor();
      if (!Ctor) return end(id, null, t("micUnsupported"));
      setNote(t("micPrivacy"));
      const rec = new Ctor();
      rec.lang = locale;
      rec.interimResults = true;
      rec.continuous = false;
      let said = "";
      let failure: string | null = null;
      const current = () => id === session.current;
      rec.onstart = () => {
        if (!current()) return;
        setPhase("listening");
        setPresence("listening");
        // The recognition gives no level: the microphone, already allowed, is read beside it.
        if (!canMeterRecognition(navigator as Parameters<typeof canMeterRecognition>[0])) return;
        openMicrophone().then(
          (stream) => {
            if (!current()) return stream.getTracks().forEach((track) => track.stop());
            beside.current = stream;
            try {
              meter.current = openMeter(stream);
            } catch {
              release();
            }
          },
          // The waves stay flat.
          () => undefined,
        );
      };
      rec.onresult = (e) => {
        if (!current()) return;
        said = Array.from(e.results)
          .map((r) => r[0]?.transcript ?? "")
          .join("");
        setInterim(said);
      };
      rec.onerror = (e) => {
        if (e.error === "not-allowed" || e.error === "service-not-allowed") failure = t("micError.denied");
        else if (e.error === "audio-capture") failure = t("micError.unavailable");
        else if (e.error !== "no-speech") failure = t("voice.failed");
      };
      rec.onend = () => {
        const words = said.trim();
        end(id, words || null, failure ?? (words ? null : t("voice.nothing")));
      };
      recognition.current = rec;
      try {
        rec.start();
      } catch {
        end(id, null, t("voice.failed"));
      }
    },
    [end, locale, release, setPresence, t],
  );

  // A recording turned into text on the server (the instance's voice or a provider).
  const listenWithServer = useCallback(
    async (id: number) => {
      try {
        const r = await record((audio) => {
          if (id !== session.current) return;
          recording.current = null;
          meter.current = null;
          if (!audio) return end(id, null, t("voice.nothing"));
          setPhase("transcribing");
          setPresence("transcribing");
          transcribeAudio(audio, locale.split("-")[0]).then(
            (said) => end(id, said.trim() || null, said.trim() ? null : t("voice.nothing")),
            (e: unknown) => end(id, null, errorMessage(e, tc)),
          );
        });
        // Cancelled while the browser was asking for the microphone.
        if (id !== session.current) return r.cancel();
        recording.current = r;
        meter.current = r.meter;
        setPhase("listening");
        setPresence("listening");
      } catch (e) {
        end(id, null, e instanceof MicrophoneError ? t(`micError.${e.reason}`) : t("micUnsupported"));
      }
    },
    [end, locale, setPresence, t, tc],
  );

  const start = useCallback(() => {
    if (active.current) return;
    // Speaking over the assistant stops it.
    speaker.stop();
    active.current = true;
    const id = ++session.current;
    setNote(null);
    setPhase("starting");
    if (mode === "system") listenWithBrowser(id);
    else void listenWithServer(id);
  }, [listenWithBrowser, listenWithServer, mode]);

  const cancel = useCallback(() => {
    const [rec, r] = [recognition.current, recording.current];
    end(session.current, null, null);
    rec?.abort();
    r?.cancel();
  }, [end]);

  const finish = useCallback(() => {
    if (recording.current) recording.current.stop();
    else if (recognition.current) {
      // The last words may still be on their way: `onend` follows.
      release();
      setPhase("transcribing");
      setPresence("transcribing");
      recognition.current.stop();
    } else cancel();
  }, [cancel, release, setPresence]);

  // Leaving the page releases the microphone.
  useEffect(
    () => () => {
      session.current++;
      active.current = false;
      recognition.current?.abort();
      recording.current?.cancel();
      release();
    },
    [release],
  );

  return { phase, interim, note, meter, start, finish, cancel };
}
