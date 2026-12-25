"use client";

import { useEffect, useRef, useState } from "react";
import { useMe, useWakePhrase } from "@/lib/api";
import { tellDesktop } from "@/lib/desktopApp";
import { canMeterRecognition, MicrophoneError } from "@/lib/microphone";
import { useUi } from "@/lib/store";
import { nextTry } from "@bragnan/wake";
import { choose, readChosen, useWake } from "@/lib/wake";
import { openEar, type Ear } from "@/lib/wakeEar";

/** One tab of a browser listens: two would answer together. */
const LOCK = "bragnan-wake";
/** Heard, but nothing came of it (the microphone was refused…): it listens again after this. */
const NOTHING_CAME_MS = 6_000;

/** Waits for its turn to listen, and keeps it until `signal` ends. */
function turn(signal: AbortSignal, begin: () => void) {
  if (!navigator.locks) return begin();
  navigator.locks
    .request(LOCK, { signal }, () => {
      begin();
      return new Promise<void>((done) => signal.addEventListener("abort", () => done(), { once: true }));
    })
    // Left before its turn.
    .catch(() => undefined);
}

/**
 * Listens for the person's phrase while the app is open, when they asked this device to. It shows nothing:
 * the header (`WakeButton`) says what it does and stops it, and the sphere watches.
 */
export function WakeWatcher() {
  const user = useMe().data?.user.id;
  const { data } = useWakePhrase();
  const { chosen, paused, choosing, attempt, state, set } = useWake();
  const presence = useUi((s) => s.presence);
  const [ready, setReady] = useState(false);
  const [heard, setHeard] = useState(false);
  // Counted for one attempt: when somebody asks to try again, the count starts over.
  const [failed, setFailed] = useState({ attempt, count: 0 });
  const failures = failed.attempt === attempt ? failed.count : 0;
  const ear = useRef<Ear | null>(null);
  const phrase = data?.allowed ? data.phrase : null;

  useEffect(() => {
    if (user) readChosen(user);
  }, [user]);
  // Forgotten, on this device or another: nothing is left to listen for.
  useEffect(() => {
    if (user && chosen && data && !data.phrase) choose(user, false);
  }, [user, chosen, data]);

  const wanted = !!phrase && chosen && !paused && !choosing;
  // Somebody speaks to Bragnan already, or it speaks: it would hear itself.
  const busy = heard || presence === "listening" || presence === "transcribing" || presence === "speaking";
  // On a phone and in Safari, a second microphone silences the first: this one is given back.
  const [shares] = useState(
    () =>
      typeof navigator !== "undefined" &&
      canMeterRecognition(navigator as Parameters<typeof canMeterRecognition>[0]),
  );
  const open = wanted && (shares || !busy);

  useEffect(() => {
    if (!open) return;
    const left = new AbortController();
    let mine: Ear | null = null;
    const lost = (why: "denied" | "unavailable" | "unsupported" | "failed") => {
      if (left.signal.aborted) return;
      setReady(false);
      mine?.close();
      ear.current = mine = null;
      const wait = why === "failed" || why === "unavailable" ? nextTry(failures + 1) : null;
      if (wait === null) return set({ state: "trouble", trouble: why });
      const timer = window.setTimeout(() => setFailed({ attempt, count: failures + 1 }), wait);
      left.signal.addEventListener("abort", () => window.clearTimeout(timer));
    };
    set({ state: "elsewhere", trouble: null });
    turn(left.signal, () => {
      if (left.signal.aborted) return;
      set({ state: "starting" });
      openEar(
        (news) => {
          if (left.signal.aborted) return;
          if (news.kind === "ready") {
            setReady(true);
          } else if (news.kind === "failed") {
            lost(news.old ? "unsupported" : "failed");
          } else if (news.kind === "spotted") {
            mine?.order({ kind: "rest" });
            mine?.chime();
            tellDesktop("heard");
            setHeard(true);
            const ui = useUi.getState();
            ui.closePanel();
            ui.setMenuOpen(false);
            ui.requestListen({ byPhrase: true });
          }
        },
        () => lost("unavailable"),
      ).then(
        (opened) => {
          if (left.signal.aborted) return opened.close();
          ear.current = mine = opened;
        },
        (e: unknown) => lost(e instanceof MicrophoneError ? e.reason : "failed"),
      );
    });
    return () => {
      left.abort();
      mine?.close();
      ear.current = null;
      setReady(false);
    };
  }, [open, attempt, failures, set]);

  // It listens once it is ready, and rests while somebody speaks.
  const sounds = phrase?.sounds;
  const sensitivity = phrase?.sensitivity;
  useEffect(() => {
    if (!ready || !sounds || !sensitivity) return;
    if (busy) ear.current?.order({ kind: "rest" });
    else ear.current?.order({ kind: "watch", lines: sounds, sensitivity });
    set({ state: busy ? "resting" : "watching" });
  }, [ready, busy, sounds, sensitivity, set]);

  // It was heard: what follows is the business of the composer, until Bragnan is at rest again.
  const listening = presence === "listening";
  const listened = useRef(false);
  useEffect(() => {
    if (!heard) {
      listened.current = false;
      return;
    }
    if (listening) listened.current = true;
    else if (listened.current) return setHeard(false);
    if (listened.current) return;
    const timer = window.setTimeout(() => setHeard(false), NOTHING_CAME_MS);
    return () => window.clearTimeout(timer);
  }, [heard, listening]);

  useEffect(() => {
    if (!wanted) set({ state: chosen && phrase && paused ? "paused" : "off" });
  }, [wanted, chosen, phrase, paused, set]);

  // The app for computers keeps its window alive for this, and has its own button to pause it by the clock.
  // It is told when the microphone is asked for: WebKit opens none for a page that is not on a screen.
  const known = !!user && !!data;
  const word = !known
    ? null
    : !phrase || !chosen
      ? "off"
      : paused || state === "trouble"
        ? "paused"
        : state === "starting"
          ? "opens"
          : state === "watching" || state === "resting"
            ? "listens"
            : null;
  useEffect(() => {
    if (word) tellDesktop(word);
  }, [word]);
  useEffect(() => {
    const onDesktop = (e: Event) => {
      const said = (e as CustomEvent<{ listen?: unknown } | null>).detail?.listen;
      if (said === true) useWake.getState().again();
      if (said === false) set({ paused: true });
    };
    window.addEventListener("bragnan:desktop", onDesktop);
    return () => window.removeEventListener("bragnan:desktop", onDesktop);
  }, [set]);

  return null;
}
