"use client";

import { useTranslations } from "next-intl";
import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { heard as asHeard } from "@bragnan/client/speech";
import { transcribeAudio, useSetVoiceSettings, useTellSystemVoice, useVoiceSettings } from "@/lib/api";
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

const joined = (before: string, said: string) => asHeard([before, said]);

function speechRecognitionCtor(): (new () => SpeechRecognitionLike) | null {
  if (typeof window === "undefined") return null;
  const w = window as unknown as Record<string, unknown>;
  return (w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null) as
    (new () => SpeechRecognitionLike) | null;
}

/** `starting`: waiting for the microphone, or for the person to allow it. */
export type VoicePhase = "idle" | "starting" | "listening" | "transcribing";

/** `pauses`: a silence ends it (a conversation); otherwise only the person does. */
export interface Listening {
  pauses: boolean;
  /** The language spoken, when it is not that of the app: as recognitions name it, `fr-FR`. */
  language?: string;
}

/** The browser's recognition gives up after a while: listening again is not worth it this quickly. */
const TOO_SOON_MS = 400;
const TOO_SOON_TIMES = 5;

/** The microphone opens in a moment, except when the device asks for it first: after this, what to do is said. */
const OPENS_MS = 5_000;
/** Nothing was understood since it listens: said too, and it goes on listening. */
const QUIET_MS = 10_000;
/** The last words are on their way: a recognition that never says it ended does not keep the others. */
const LAST_WORDS_MS = 4_000;

export interface Voice {
  phase: VoicePhase;
  /** Words understood so far (the browser's recognition only). */
  interim: string;
  /** Something to tell the person: privacy, an error, nothing heard. */
  note: string | null;
  /**
   * It does not go as it should, and nothing says so by itself: the microphone does not open, or nothing is
   * understood. The browser of a phone stays silent about it. `again` starts over, with what was said.
   */
  stuck: { why: "opening" | "quiet"; again: () => void } | null;
  /** The microphone's level, read by the waves at each frame; null when it cannot be read. */
  meter: RefObject<Meter | null>;
  start: (how: Listening) => void;
  /**
   * What the browser's recognition does with what is said, to read before the first time: `null` when there
   * is nothing to read. Going on starts listening, with the browser or with the server.
   */
  toRead: {
    /** Whether this server can listen instead. */
    server: boolean;
    goOn: (mode: "system" | "local") => void;
    leave: () => void;
  } | null;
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
  const [slow, setSlow] = useState<"opening" | "quiet" | null>(null);
  const setPresence = useUi((s) => s.setPresence);
  const settings = useVoiceSettings();
  const mode = settings.data?.mode ?? "system";
  const told = settings.data?.system_told ?? false;
  const [asked, setAsked] = useState<Listening | null>(null);
  const tell = useTellSystemVoice();
  const change = useSetVoiceSettings();

  const session = useRef(0);
  const active = useRef(false);
  const recognition = useRef<SpeechRecognitionLike | null>(null);
  const recording = useRef<Recording | null>(null);
  const meter = useRef<Meter | null>(null);
  /** The microphone opened beside the browser's recognition, only to read its level. */
  const beside = useRef<MediaStream | null>(null);
  /** The person asked to finish: the end of the recognition is then the end of the session. */
  const finishing = useRef(false);
  /** Says that nothing happens, once it has been long enough. */
  const patience = useRef<number | undefined>(undefined);
  /** How the session under way listens, by what, and what was said in it so far. */
  const under = useRef<{ how: Listening; by: typeof mode; words: string } | null>(null);
  const heard = useRef(onHeard);
  useEffect(() => {
    heard.current = onHeard;
  });

  const waitFor = useCallback((why: "opening" | "quiet" | null) => {
    window.clearTimeout(patience.current);
    setSlow(null);
    if (why)
      patience.current = window.setTimeout(() => setSlow(why), why === "opening" ? OPENS_MS : QUIET_MS);
  }, []);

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
      under.current = null;
      release();
      waitFor(null);
      setPhase("idle");
      setInterim("");
      setPresence("idle");
      if (why) setNote(why);
      if (said) heard.current(said);
    },
    [release, setPresence, waitFor],
  );

  // The browser's own recognition (system mode).
  const listenWithBrowser = useCallback(
    (id: number, { pauses, language }: Listening) => {
      const Ctor = speechRecognitionCtor();
      if (!Ctor) return end(id, null, t("micUnsupported"));
      const rec = new Ctor();
      rec.lang = language ?? locale;
      rec.interimResults = true;
      rec.continuous = !pauses;
      // What was said before the browser stopped by itself, and since it listens again.
      let before = under.current?.words ?? "";
      let said = "";
      let began = 0;
      let soon = 0;
      let failure: string | null = null;
      const current = () => id === session.current;
      rec.onstart = () => {
        if (!current()) return;
        began = performance.now();
        // It starts over after each silence: the words already there say that it hears.
        waitFor(before ? null : "quiet");
        setPhase("listening");
        setPresence("listening");
        if (beside.current) return;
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
        said = asHeard(Array.from(e.results, (r) => r[0]?.transcript ?? ""));
        const words = joined(before, said);
        if (words) waitFor(null);
        if (under.current) under.current.words = words;
        setInterim(words);
      };
      rec.onerror = (e) => {
        if (e.error === "not-allowed") failure = t("micError.denied");
        else if (e.error === "service-not-allowed") failure = t("micError.recognition");
        else if (e.error === "audio-capture") failure = t("micError.unavailable");
        else if (e.error !== "no-speech") failure = t("voice.failed");
      };
      rec.onend = () => {
        const words = joined(before, said);
        soon = performance.now() - began < TOO_SOON_MS ? soon + 1 : 0;
        // Browsers stop after a silence or a minute, whatever they are asked: it goes on from there.
        if (!pauses && current() && !finishing.current && !failure && soon < TOO_SOON_TIMES) {
          before = words;
          said = "";
          try {
            return rec.start();
          } catch {
            // What was heard until here is kept.
          }
        }
        end(id, words || null, failure ?? (words ? null : t("voice.nothing")));
      };
      recognition.current = rec;
      if (before) setInterim(before);
      try {
        rec.start();
      } catch {
        end(id, before || null, t("voice.failed"));
      }
    },
    [end, locale, release, setPresence, t, waitFor],
  );

  // A recording turned into text on the server (the instance's voice or a provider).
  const listenWithServer = useCallback(
    async (id: number, how: Listening) => {
      try {
        const r = await record((audio) => {
          if (id !== session.current) return;
          recording.current = null;
          meter.current = null;
          if (!audio) return end(id, null, t("voice.nothing"));
          setPhase("transcribing");
          setPresence("transcribing");
          transcribeAudio(audio, (how.language ?? locale).split("-")[0]).then(
            (said) => end(id, said.trim() || null, said.trim() ? null : t("voice.nothing")),
            (e: unknown) => end(id, null, errorMessage(e, tc)),
          );
        }, how);
        // Cancelled while the browser was asking for the microphone.
        if (id !== session.current) return r.cancel();
        recording.current = r;
        meter.current = r.meter;
        waitFor(null);
        setPhase("listening");
        setPresence("listening");
      } catch (e) {
        end(id, null, e instanceof MicrophoneError ? t(`micError.${e.reason}`) : t("micUnsupported"));
      }
    },
    [end, locale, setPresence, t, tc, waitFor],
  );

  const begin = useCallback(
    (how: Listening, by: typeof mode, words = "") => {
      if (active.current) return;
      finishing.current = false;
      // Speaking over the assistant stops it.
      speaker.stop();
      active.current = true;
      const id = ++session.current;
      under.current = { how, by, words };
      setNote(null);
      waitFor("opening");
      setPhase("starting");
      if (by === "system") listenWithBrowser(id, how);
      else void listenWithServer(id, how);
    },
    [listenWithBrowser, listenWithServer, waitFor],
  );

  const start = useCallback(
    (how: Listening) => {
      if (active.current) return;
      if (mode === "system" && !told && speechRecognitionCtor()) {
        setNote(null);
        setAsked(how);
      } else begin(how, mode);
    },
    [begin, mode, told],
  );

  const goOn = (by: "system" | "local") => {
    const how = asked;
    setAsked(null);
    if (!how) return;
    // Listening starts in the click itself: a browser gives its microphone to nothing else.
    begin(how, by);
    // Not kept because the server did not answer: it is said again next time.
    if (by === "system") tell.mutate();
    else if (settings.data)
      change.mutate(
        { ...settings.data, mode: "local", provider_id: null, stt_model: null, tts_model: null, voice: null },
        { onError: (e) => setNote(errorMessage(e, tc)) },
      );
  };

  const cancel = useCallback(() => {
    const [rec, r] = [recognition.current, recording.current];
    end(session.current, null, null);
    rec?.abort();
    r?.cancel();
  }, [end]);

  const again = useCallback(() => {
    const now = under.current;
    if (!now) return;
    cancel();
    // In the click itself, and with what was already said.
    begin(now.how, now.by, now.words);
  }, [begin, cancel]);

  const finish = useCallback(() => {
    if (recording.current) recording.current.stop();
    else if (recognition.current) {
      // The last words may still be on their way: `onend` follows, or not, on some phones.
      const [id, rec] = [session.current, recognition.current];
      finishing.current = true;
      release();
      waitFor(null);
      setPhase("transcribing");
      setPresence("transcribing");
      window.setTimeout(() => {
        const words = id === session.current ? under.current?.words : undefined;
        if (words === undefined) return;
        end(id, words || null, words ? null : t("voice.nothing"));
        rec.abort();
      }, LAST_WORDS_MS);
      rec.stop();
    } else cancel();
  }, [cancel, end, release, setPresence, t, waitFor]);

  // A phone takes the microphone from an app that is left, and does not always say so: what was said is kept.
  useEffect(() => {
    const onLeft = () => {
      if (document.visibilityState !== "hidden" || !active.current || finishing.current) return;
      if (canMeterRecognition(navigator as Parameters<typeof canMeterRecognition>[0])) return;
      if (recognition.current || recording.current) finish();
    };
    document.addEventListener("visibilitychange", onLeft);
    return () => document.removeEventListener("visibilitychange", onLeft);
  }, [finish]);

  // Leaving the page releases the microphone.
  useEffect(
    () => () => {
      session.current++;
      active.current = false;
      recognition.current?.abort();
      recording.current?.cancel();
      release();
      window.clearTimeout(patience.current);
    },
    [release],
  );

  const toRead = asked && {
    server: settings.data?.local_available ?? false,
    goOn,
    leave: () => setAsked(null),
  };
  const stuck = slow && { why: slow, again };
  return { phase, interim, note, stuck, meter, start, toRead, finish, cancel };
}
