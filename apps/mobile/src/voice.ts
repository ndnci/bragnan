/**
 * Voice input (VO-001): the phone's own recognition in the `system` mode, otherwise a recording turned
 * into text by the instance. One session at a time; whatever ends it, the microphone is released, and
 * what a cancelled session still answers is ignored. Audio is never kept on the phone.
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
import { Listener } from "@bragnan/client/listening";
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
  /** Words understood so far (the phone's recognition only). */
  interim: string;
  /** Something to tell the person: privacy, an error, nothing heard. */
  note: string | null;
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

const drop = (file: File | null) => {
  if (file?.exists) file.delete();
};

/** `onEnd` gets what was said, or null when there is nothing. */
export function useVoice(
  mode: string,
  /** They read what the phone's recognition does with what they say. */
  told: boolean,
  session: Session | undefined,
  onEnd: (said: string | null) => void,
): Voice {
  const t = useTranslations("chat");
  const ts = useTranslations("shared.composer.voice");
  const locale = useLocale();
  const recorder = useAudioRecorder(RECORDING);
  const [phase, setPhase] = useState<VoicePhase>("idle");
  const [interim, setInterim] = useState("");
  const [note, setNote] = useState<string | null>(null);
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

  const withInstance = useCallback(
    async (id: number, { pauses, language = locale }: Listening, from: Session) => {
      const mine = () => id === turn.current;
      if (!(await requestRecordingPermissionsAsync()).granted) return end(id, null, t("micDenied"));
      if (!mine()) return;
      let timer: ReturnType<typeof setInterval> | undefined;
      let stopped = false;
      /** Releases the microphone; gives the recording, once. */
      const stop = async (): Promise<File | null> => {
        if (stopped) return null;
        stopped = true;
        clearInterval(timer);
        await recorder.stop();
        await setAudioModeAsync({ allowsRecording: false, playsInSilentMode: true });
        return recorder.uri ? new File(recorder.uri) : null;
      };
      await setAudioModeAsync({ allowsRecording: true, playsInSilentMode: true });
      await recorder.prepareToRecordAsync();
      // Cancelled while the phone was asking for the microphone.
      if (!mine()) return drop(await stop());
      recorder.record();
      const listener = new Listener(Date.now(), pauses);
      const finish = async (byPerson: boolean) => {
        const file = await stop();
        if (!file) return;
        try {
          if (mine()) setPhase("transcribing");
          // One the person ended is always heard: a quiet voice may stay under the level of speech.
          const said =
            byPerson || listener.heard ? await transcribe(file, from, language.split("-")[0]!) : "";
          end(id, said || null, said ? null : ts("nothing"));
        } finally {
          drop(file);
        }
      };
      const fail = () => end(id, null, t("voiceFailed"));
      active.current = {
        finish: () => void finish(true).catch(fail),
        cancel: () => void stop().then(drop, () => undefined),
      };
      setPhase("listening");
      timer = setInterval(() => {
        // Decibels under the loudest there is.
        level.current = 10 ** ((recorder.getStatus().metering ?? -160) / 20);
        if (listener.over(level.current, Date.now())) void finish(!pauses).catch(fail);
      }, EVERY_MS);
    },
    [end, locale, recorder, t, ts],
  );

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
  return { phase, interim, note, level, able, start, toRead, finish, cancel };
}
