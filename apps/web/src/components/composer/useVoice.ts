"use client";

import { useTranslations } from "next-intl";
import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { Pieces, Preview } from "@bragnan/client/listening";
import { heard as asHeard } from "@bragnan/client/speech";
import { ApiError } from "@bragnan/sdk";
import { transcribeAudio, useSetVoiceSettings, useTellSystemVoice, useVoiceSettings } from "@/lib/api";
import { recognitionFalters } from "@/lib/dictation";
import { dropVoice, holdVoice, keepVoice, voicesOf } from "@/lib/keptVoice";
import { errorMessage } from "@/lib/errors";
import {
  canMeterRecognition,
  MicrophoneError,
  openMeter,
  openMicrophone,
  type Meter,
} from "@/lib/microphone";
import { record, type Recording } from "@/lib/recorder";
import { secondsOf, smallerSound } from "@/lib/smallerSound";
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

/** The server works for somebody else: what is only looked at waits a little. */
const busy = (e: unknown) => e instanceof ApiError && e.status === 429;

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
/** The recognition of this device did not answer since the page was opened: this server listens, when it can. */
let silent = false;

/** Nothing was understood since it listens: said too, and it goes on listening. */
const QUIET_MS = 10_000;
/** The last words are on their way: a recognition that never says it ended does not keep the others. */
const LAST_WORDS_MS = 4_000;

type Mode = "system" | "local" | "provider";

export interface Voice {
  phase: VoicePhase;
  /** Words understood so far: by the browser as they are said, by the server piece after piece. */
  interim: string;
  /** Something to tell the person: privacy, an error, nothing heard. */
  note: string | null;
  /**
   * It does not go as it should, and nothing says so by itself: the microphone does not open, or nothing is
   * understood. The browser of a phone stays silent about it. `again` starts over, with what was said; `server` too,
   * and this server listens instead of the browser, when it can.
   */
  stuck: { why: "opening" | "quiet" | "device"; again: () => void; server: (() => void) | null } | null;
  /**
   * A recording the server did not turn into text: it stays in the page until it is, or until the person lets it go.
   * `retry` goes on from where it stopped; `leave` keeps the words that are there, and drops the rest.
   */
  kept: {
    why: string;
    words: string;
    /** On this device too: the page can be closed. */
    safe: boolean;
    retry: () => void;
    leave: () => void;
  } | null;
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

/** One dictation the server writes down, under its name on this device. */
interface Recorded {
  id: string;
  pieces: Pieces<Blob>;
  /** Kept on this device, and not only in the page. */
  safe: boolean;
  /** Written down, or not wanted any more: nothing of it stays. */
  drop: () => void;
}

/**
 * Voice input (VO-001): the browser's own recognition in the `system` mode, otherwise a recording
 * turned into text on the server. One session at a time; whatever ends it, the microphone is
 * released, and what a cancelled session still answers is ignored.
 */
export function useVoice(
  locale: string,
  onHeard: (said: string) => void,
  /** Whose words are kept on this device until they are written down; without it, they only stay in the page. */
  person?: string,
): Voice {
  const t = useTranslations("composer");
  const tc = useTranslations();
  const [phase, setPhase] = useState<VoicePhase>("idle");
  const [interim, setInterim] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const [slow, setSlow] = useState<{ why: "opening" | "quiet"; by: Mode } | null>(null);
  /** What the server could not write down, the oldest first. */
  const [kept, setKept] = useState<{ why: string; of: Recorded[] } | null>(null);
  const setPresence = useUi((s) => s.setPresence);
  const settings = useVoiceSettings();
  const chosen = settings.data?.mode ?? "system";
  const server = settings.data?.local_available ?? false;
  /** A provider is paid by the second: how long each piece lasts is told with it. */
  const paid = useRef(false);
  useEffect(() => {
    paid.current = chosen === "provider";
  }, [chosen]);
  const written = useCallback(
    async (audio: Blob, language?: string) =>
      transcribeAudio(audio, language, paid.current ? { seconds: await secondsOf(audio) } : undefined),
    [],
  );
  const [falters] = useState(() => typeof navigator !== "undefined" && recognitionFalters(navigator));
  /** This server could not listen for a device that cannot either: its recognition is tried again. */
  const [refused, setRefused] = useState(false);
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
  const under = useRef<{ how: Listening; by: Mode; words: string } | null>(null);
  const heard = useRef(onHeard);
  useEffect(() => {
    heard.current = onHeard;
  });

  const waitFor = useCallback((why: "opening" | "quiet" | null) => {
    window.clearTimeout(patience.current);
    setSlow(null);
    if (why)
      patience.current = window.setTimeout(
        () => setSlow({ why, by: under.current?.by ?? "system" }),
        why === "opening" ? OPENS_MS : QUIET_MS,
      );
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
      /** The person, or a setting of the device, does not let it listen. */
      let denied = false;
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
        denied = ["not-allowed", "service-not-allowed", "audio-capture"].includes(e.error ?? "");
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
        // A phone whose recognition is at fault says that it was interrupted, or that nobody spoke.
        const why = falters && !denied ? t("voice.device") : (failure ?? t("voice.nothing"));
        end(id, words || null, words && (!failure || (falters && !denied)) ? null : why);
      };
      recognition.current = rec;
      if (before) setInterim(before);
      try {
        rec.start();
      } catch {
        end(id, before || null, t("voice.failed"));
      }
    },
    [end, falters, locale, release, setPresence, t, waitFor],
  );

  /** A dictation for the server: each piece is on this device before it is sent, and as long as it waits. */
  const recorded = useCallback(
    (language: string | undefined, before: string, onWords: (words: string) => void) => {
      const id = crypto.randomUUID();
      const at = Date.now();
      let line = Promise.resolve();
      let held = false;
      let gone = false;
      const save = (words: string, sounds: readonly Blob[]) => {
        if (!person) return;
        const now = [...sounds];
        line = line.then(async () => {
          if (gone) return;
          if (!held) held = await holdVoice(id);
          if (now.length === 0) await dropVoice(id);
          else taken.safe = await keepVoice({ id, person, at, language, words, sounds: now });
        });
      };
      const pieces = new Pieces<Blob>(
        (audio) => written(audio, language),
        (words, waiting) => {
          save(words, waiting);
          onWords(words);
        },
        before,
        [],
        smallerSound,
      );
      const taken: Recorded = {
        id,
        pieces,
        safe: false,
        drop: () => {
          gone = true;
          pieces.drop();
          void line.then(() => dropVoice(id));
        },
      };
      const add = (audio: Blob) => {
        save(pieces.known, [...pieces.left, audio]);
        pieces.add(audio);
      };
      return { taken, add };
    },
    [person, written],
  );

  // What was said before the page was closed, and is not written down.
  useEffect(() => {
    if (!person) return;
    let here = true;
    void voicesOf(person).then((all) => {
      if (!here || all.length === 0) return;
      const of = all.map(({ id, at, language, words, sounds }): Recorded => {
        const pieces = new Pieces<Blob>(
          (audio) => written(audio, language),
          (said, waiting) => {
            if (waiting.length > 0)
              void keepVoice({ id, person, at, language, words: said, sounds: [...waiting] });
          },
          words,
          sounds,
          smallerSound,
        );
        const drop = () => {
          pieces.drop();
          void dropVoice(id);
        };
        return { id, pieces, safe: true, drop };
      });
      setKept((now) => ({ why: now?.why ?? t("voice.waits"), of: [...of, ...(now?.of ?? [])] }));
    });
    return () => {
      here = false;
    };
    // Once for each person: the words of the note follow the language it was read in.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [person]);

  // A recording turned into text on the server (the instance's voice or a provider).
  const listenWithServer = useCallback(
    async (id: number, how: Listening, by: Mode) => {
      // Said before this server took over from the browser.
      const before = under.current?.words ?? "";
      if (before) setInterim(before);
      const language = (how.language ?? locale).split("-")[0];
      const { taken, add } = recorded(language, before, (words) => {
        if (id === session.current) setInterim(words);
      });
      const { pieces } = taken;
      let preview: Preview<Blob> | null = null;
      const onDone = async () => {
        preview?.stop();
        if (id !== session.current) return;
        recording.current = null;
        meter.current = null;
        setPhase("transcribing");
        setPresence("transcribing");
        try {
          const words = await pieces.words();
          taken.drop();
          end(id, words || null, words ? null : t("voice.nothing"));
        } catch (e) {
          // Cancelled meanwhile: the person dropped it.
          if (id !== session.current) return taken.drop();
          if (chosen === "system") setRefused(true);
          const why = errorMessage(e, tc);
          setKept((all) => ({ why, of: [...(all?.of ?? []), taken] }));
          end(id, null, null);
        }
      };
      try {
        const r = await record({ onPiece: add, onDone: () => void onDone() }, how);
        // Cancelled while the browser was asking for the microphone.
        if (id !== session.current) return r.cancel();
        // The words appear while they are said, when this server writes them: a provider would be paid twice.
        if (by === "local")
          preview = new Preview<Blob>(
            r.soFar,
            (audio) => transcribeAudio(audio, language, { preview: true }),
            (words) => {
              if (id === session.current && words) setInterim(joined(pieces.known, words));
            },
            busy,
          );
        recording.current = {
          ...r,
          cancel: () => {
            preview?.stop();
            r.cancel();
            taken.drop();
          },
        };
        meter.current = r.meter;
        waitFor(null);
        setPhase("listening");
        setPresence("listening");
      } catch (e) {
        end(id, null, e instanceof MicrophoneError ? t(`micError.${e.reason}`) : t("micUnsupported"));
      }
    },
    [chosen, end, locale, recorded, setPresence, t, tc, waitFor],
  );

  /** Asks the server again for what it did not write down. */
  const retry = useCallback(async () => {
    if (active.current || !kept) return;
    active.current = true;
    const id = ++session.current;
    setNote(null);
    setPhase("transcribing");
    setPresence("transcribing");
    try {
      const said: string[] = [];
      for (const { pieces } of kept.of) said.push(await pieces.words());
      if (id !== session.current) return;
      setKept(null);
      for (const one of kept.of) one.drop();
      const words = asHeard(said);
      end(id, words || null, words ? null : t("voice.nothing"));
    } catch (e) {
      if (id !== session.current) return;
      setKept({ ...kept, why: errorMessage(e, tc) });
      end(id, null, null);
    }
  }, [end, kept, setPresence, t, tc]);

  const begin = useCallback(
    (how: Listening, by: Mode, words = "") => {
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
      else void listenWithServer(id, how, by);
    },
    [listenWithBrowser, listenWithServer, waitFor],
  );

  const start = useCallback(
    (how: Listening) => {
      if (active.current) return;
      // What the browser does badly is done by this server, where nothing leaves it.
      const by = chosen === "system" && server && !refused && (falters || silent) ? "local" : chosen;
      if (by === "system" && !told && speechRecognitionCtor()) {
        setNote(null);
        setAsked(how);
      } else begin(how, by);
    },
    [begin, chosen, falters, refused, server, told],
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
        { ...settings.data, as_instance: false, mode: "local", provider_id: null, stt_model: null },
        { onError: (e) => setNote(errorMessage(e, tc)) },
      );
  };

  const cancel = useCallback(() => {
    const [rec, r] = [recognition.current, recording.current];
    end(session.current, null, null);
    rec?.abort();
    r?.cancel();
  }, [end]);

  const again = useCallback(
    (by?: Mode) => {
      const now = under.current;
      if (!now) return;
      cancel();
      // In the click itself, and with what was already said.
      begin(now.how, by ?? now.by, now.words);
    },
    [begin, cancel],
  );
  const instead = useCallback(() => {
    silent = true;
    again("local");
  }, [again]);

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
    server,
    goOn,
    leave: () => setAsked(null),
  };
  const bySystem = slow?.by === "system";
  const stuck = slow && {
    why: falters && bySystem ? ("device" as const) : slow.why,
    again: () => again(),
    server: bySystem && server && !refused ? instead : null,
  };
  const leave = useCallback(() => {
    if (!kept) return;
    setKept(null);
    const words = asHeard(kept.of.map((one) => one.pieces.known));
    for (const one of kept.of) one.drop();
    if (words) heard.current(words);
  }, [kept]);
  const left =
    kept && phase === "idle"
      ? {
          why: kept.why,
          words: asHeard(kept.of.map((one) => one.pieces.known)),
          safe: kept.of.every((one) => one.safe),
          retry: () => void retry(),
          leave,
        }
      : null;
  return { phase, interim, note, stuck, kept: left, meter, start, toRead, finish, cancel };
}
