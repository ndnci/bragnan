/**
 * Voice input (VO-001): the phone's own recognition in the `system` mode, otherwise a recording turned
 * into text by the instance, piece by piece while the person speaks. One session at a time; whatever ends it, the
 * microphone is released, and what a cancelled session still answers is ignored. A recording stays on the phone only
 * until its words are there (`keptVoice.ts`).
 */
import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import {
  RecordingPresets,
  requestRecordingPermissionsAsync,
  setAudioModeAsync,
  useAudioRecorder,
} from "expo-audio";
import { File } from "expo-file-system";
import { useLocale, useTranslations } from "use-intl";
import type { Session } from "@bragnan/client";
import { Cutter, Listener, Pieces } from "@bragnan/client/listening";
import { heard as asHeard } from "@bragnan/client/speech";
import { forgetVoice, Kept, keptVoices } from "./keptVoice";
import { canRecognize, recognize, type Recognition } from "./recognition";
import { stopSpeaking } from "./speaker";
import { quiet } from "./wake";

/** `starting`: waiting for the microphone, or for the person to allow it. */
export type VoicePhase = "idle" | "starting" | "listening" | "transcribing";

/** How often the microphone's level is read. */
const EVERY_MS = 80;
/** One voice, whose level is said while it records. */
const RECORDING = { ...RecordingPresets.HIGH_QUALITY, numberOfChannels: 1, isMeteringEnabled: true };

/** `language`: the one spoken, as recognitions name it (`fr-FR`), when it is not that of the app. */
type Listening = { pauses: boolean; language?: string };

export interface Voice {
  phase: VoicePhase;
  /** Words understood so far: by the phone as they are said, by the instance piece after piece. */
  interim: string;
  /** Something to tell the person: privacy, an error, nothing heard. */
  note: string | null;
  /**
   * A dictation the instance did not write down: it stays on this phone until it is, or until the person lets it go.
   * `leave` keeps the words that are there, and drops the rest.
   */
  kept: { why: string; words: string; retry: () => void; leave: () => void } | null;
  /** The microphone's level now, 0 to 1. */
  level: RefObject<number>;
  /** Whether it can hear here at all: if not, the person has the microphone of their keyboard. */
  able: boolean;
  /** `pauses`: a silence ends it (a conversation); otherwise only the person does. */
  start: (how: Listening) => void;
  /**
   * What the phone's recognition does with what is said, to read before the first time: `null` when there is
   * nothing to read. Going on listens, with the phone or with the instance.
   */
  toRead: { goOn: (by: "system" | "local") => void; leave: () => void } | null;
  /** Stops listening and keeps what was said. */
  finish: () => void;
  /** Stops and drops what was said. */
  cancel: () => void;
}

/** Sends a recording to the instance, which gives its words. */
async function transcribe(file: File, session: Session, language: string): Promise<string> {
  const r = await session.fetch(
    `${session.instance.url}/api/v1/voice/transcribe?language=${encodeURIComponent(language)}`,
    { method: "POST", headers: { "content-type": "audio/mp4" }, body: await file.bytes() },
  );
  if (!r.ok) throw new Error(`transcribe ${r.status}`);
  return ((await r.json()) as { text?: string }).text?.trim() ?? "";
}

/** One dictation the instance writes down. */
interface Recorded {
  pieces: Pieces<File>;
  /** Written down, or not wanted any more: nothing of it stays. */
  drop: () => void;
}

/** `onEnd` gets what was said, or null when there is nothing. */
export function useVoice(
  mode: string,
  /** They read what the phone's recognition does with what they say. */
  told: boolean,
  session: Session | undefined,
  onEnd: (said: string | null) => void,
  /** Whose dictations are shown again when the app was closed before they were written down; none without it. */
  person?: string,
): Voice {
  const t = useTranslations("chat");
  const ts = useTranslations("shared.composer.voice");
  const locale = useLocale();
  const recorder = useAudioRecorder(RECORDING);
  const [phase, setPhase] = useState<VoicePhase>("idle");
  const [interim, setInterim] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const [kept, setKept] = useState<{ why: string; of: Recorded[] } | null>(null);
  const whose = session && `${session.instance.url} ${person ?? ""}`;
  const level = useRef(0);
  const turn = useRef(0);
  const busy = useRef(false);
  const active = useRef<Recognition | null>(null);
  const latest = useRef(onEnd);
  useEffect(() => {
    latest.current = onEnd;
  });

  /** Ends session `id`, once, with what was said or why there is nothing. */
  const end = useCallback((id: number, said: string | null, why: string | null) => {
    if (id !== turn.current || !busy.current) return;
    turn.current++;
    busy.current = false;
    active.current = null;
    level.current = 0;
    setPhase("idle");
    setInterim("");
    setNote(why);
    latest.current(said);
  }, []);

  const withPhone = useCallback(
    async (id: number, { pauses, language = locale }: Listening) => {
      const mine = () => id === turn.current;
      const r = await recognize(language, pauses, {
        onStart: () => {
          if (mine()) setPhase("listening");
        },
        onWords: (words) => {
          if (mine()) setInterim(words);
        },
        onLevel: (l) => {
          if (mine()) level.current = l;
        },
        onEnd: (words, failed) =>
          end(
            id,
            words || null,
            words ? null : failed ? t(failed === "denied" ? "micDenied" : "voiceFailed") : ts("nothing"),
          ),
      });
      if (mine()) active.current = r;
      else r?.cancel();
    },
    [end, locale, t, ts],
  );

  // What was said before the app was closed, and is not written down.
  useEffect(() => {
    if (!session || !person || !whose) return;
    let here = true;
    void keptVoices(whose).then((all) => {
      if (!here || all.length === 0) return;
      const of = all.map(({ id, language, words, sounds }): Recorded => ({
        pieces: new Pieces((f) => transcribe(f, session, language), undefined, words, sounds),
        drop: () => forgetVoice(id),
      }));
      setKept((now) => ({ why: now?.why ?? ts("waits"), of: [...of, ...(now?.of ?? [])] }));
    });
    return () => {
      here = false;
    };
    // Once for each person: the words of the note follow the language it was read in.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [whose, person]);

  const withInstance = useCallback(
    async (id: number, { pauses, language = locale }: Listening, from: Session) => {
      const mine = () => id === turn.current;
      if (!(await requestRecordingPermissionsAsync()).granted) return end(id, null, t("micDenied"));
      if (!mine()) return;
      let timer: ReturnType<typeof setInterval> | undefined;
      let stopped = false;
      const spoken = language.split("-")[0]!;
      const files = new Kept(`${Date.now()}-${id}`, whose ?? "", spoken);
      const pieces = new Pieces<File>(
        (f) => transcribe(f, from, spoken),
        (words, waiting) => {
          files.said(words, waiting);
          if (mine()) setInterim(words);
        },
      );
      const taken: Recorded = {
        pieces,
        drop: () => {
          pieces.drop();
          files.forget();
        },
      };
      /** What the recorder does is done one thing after the other: a piece ends while the person presses "Finish". */
      let line: Promise<unknown> = Promise.resolve();
      const then = <T>(work: () => Promise<T>): Promise<T> => {
        const done = line.then(work);
        line = done.catch(() => undefined);
        return done;
      };
      /** Ends the piece under way, and keeps it when something was said in it. */
      const close = async (keep: boolean) => {
        await recorder.stop();
        const file = recorder.uri ? new File(recorder.uri) : null;
        if (file && keep) pieces.add(await files.add(file));
        else if (file?.exists) file.delete();
      };
      /** Releases the microphone, once. */
      const stop = (keep: boolean) =>
        then(async () => {
          await close(keep);
          await setAudioModeAsync({ allowsRecording: false, playsInSilentMode: true });
        });
      await setAudioModeAsync({ allowsRecording: true, playsInSilentMode: true });
      await recorder.prepareToRecordAsync();
      // Cancelled while the phone was asking for the microphone.
      if (!mine()) return stop(false);
      recorder.record();
      const listener = new Listener(Date.now(), pauses);
      const cutter = new Cutter(Date.now());
      let handed = 0;
      /** A long dictation goes in pieces, cut where the person pauses, while it goes on. */
      const cut = () => {
        const { sound } = cutter;
        cutter.restart(Date.now());
        if (sound) handed++;
        void then(async () => {
          if (stopped) return;
          await close(sound);
          await recorder.prepareToRecordAsync();
          recorder.record();
        }).catch(() => finish(true).catch(fail));
      };
      const finish = async (byPerson: boolean) => {
        if (stopped) return;
        stopped = true;
        clearInterval(timer);
        const any = byPerson || listener.heard;
        // The only piece is kept however quiet it is, when the person ended it: a voice may stay under the level of speech.
        await stop(any && (cutter.sound || handed === 0));
        if (mine()) setPhase("transcribing");
        try {
          const said = await pieces.words();
          taken.drop();
          end(id, said || null, said ? null : ts("nothing"));
        } catch {
          // Cancelled meanwhile: the person dropped it.
          if (!mine()) return taken.drop();
          setKept((all) => ({ why: ts("waits"), of: [...(all?.of ?? []), taken] }));
          end(id, null, null);
        }
      };
      const fail = () => end(id, null, t("voiceFailed"));
      active.current = {
        finish: () => void finish(true).catch(fail),
        cancel: () => {
          const recording = !stopped;
          stopped = true;
          clearInterval(timer);
          // While its words are waited for, nothing records any more.
          void (recording ? stop(false) : Promise.resolve()).catch(() => undefined).then(taken.drop);
        },
      };
      setPhase("listening");
      timer = setInterval(() => {
        // Decibels under the loudest there is.
        level.current = 10 ** ((recorder.getStatus().metering ?? -160) / 20);
        const now = Date.now();
        if (listener.over(level.current, now)) void finish(!pauses).catch(fail);
        else if (cutter.over(level.current, now)) cut();
      }, EVERY_MS);
    },
    [end, locale, recorder, t, ts, whose],
  );

  /** Asks the instance again for what it did not write down. */
  const retry = async () => {
    if (busy.current || !kept) return;
    busy.current = true;
    const id = ++turn.current;
    setNote(null);
    setPhase("transcribing");
    try {
      const said: string[] = [];
      for (const { pieces } of kept.of) said.push(await pieces.words());
      if (id !== turn.current) return;
      setKept(null);
      for (const one of kept.of) one.drop();
      const words = asHeard(said);
      end(id, words || null, words ? null : ts("nothing"));
    } catch {
      end(id, null, null);
    }
  };
  const words = asHeard(kept?.of.map((one) => one.pieces.known) ?? []);
  const leave = () => {
    setKept(null);
    for (const one of kept?.of ?? []) one.drop();
    if (words) latest.current(words);
  };

  const [asked, setAsked] = useState<Listening | null>(null);
  const begin = useCallback(
    (how: Listening, by: string) => {
      if (busy.current || !session) return;
      // Speaking over the assistant stops it.
      stopSpeaking();
      busy.current = true;
      const id = ++turn.current;
      setNote(null);
      setPhase("starting");
      void quiet()
        .then(() => {
          // Cancelled while the microphone was given back by what listens for the phrase.
          if (id !== turn.current) return;
          return by === "system" ? withPhone(id, how) : withInstance(id, how, session);
        })
        .catch(() => end(id, null, t("voiceFailed")));
    },
    [end, session, t, withInstance, withPhone],
  );
  const start = useCallback(
    (how: Listening) => {
      if (busy.current) return;
      if (mode === "system" && !told) {
        setNote(null);
        setAsked(how);
      } else begin(how, mode);
    },
    [begin, mode, told],
  );
  const toRead = asked && {
    goOn: (by: "system" | "local") => {
      setAsked(null);
      begin(asked, by);
    },
    leave: () => {
      setAsked(null);
      latest.current(null);
    },
  };

  const cancel = useCallback(() => {
    const now = active.current;
    end(turn.current, null, null);
    now?.cancel();
  }, [end]);

  const finish = useCallback(() => {
    if (!active.current) return cancel();
    setPhase("transcribing");
    active.current.finish();
  }, [cancel]);

  // Leaving the screen for good releases the microphone.
  useEffect(
    () => () => {
      turn.current++;
      active.current?.cancel();
    },
    [],
  );

  const able = mode === "system" ? canRecognize() : !!session;
  const left = kept && phase === "idle" ? { why: kept.why, words, retry: () => void retry(), leave } : null;
  return { phase, interim, note, kept: left, level, able, start, toRead, finish, cancel };
}
