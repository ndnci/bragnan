/** Listens for the person's phrase while the app is on the screen, when they asked this phone to. */
import { useEffect, useRef, useState } from "react";
import { AppState } from "react-native";
import { useRouter } from "expo-router";
import { nextTry } from "@bragnan/wake";
import { choose, useChoices } from "@/phone";
import { useSpeaking } from "@/speaker";
import { useApp } from "@/state";
import { heardPhrase, setWake, useWake, useWakePhrase, type WakeTrouble } from "@/wake";
import { Ear } from "./Ear";

/** Heard, but nothing came of it (nobody spoke, the microphone was refused…): it listens again after this. */
const NOTHING_CAME_MS = 6_000;

export function WakeWatcher() {
  const { instance } = useApp();
  const router = useRouter();
  const choices = useChoices();
  const { data } = useWakePhrase();
  const { paused, choosing, talking, attempt, trouble } = useWake();
  const speaking = useSpeaking();
  const [active, setActive] = useState(AppState.currentState !== "background");
  const [ready, setReady] = useState(false);
  const [heard, setHeard] = useState(false);
  const [failures, setFailures] = useState(0);
  const phrase = data?.allowed ? data.phrase : null;
  const chosen = !!instance && !!choices?.wakes.includes(instance.id);

  useEffect(() => {
    const said = AppState.addEventListener("change", (s) => setActive(s !== "background"));
    return () => said.remove();
  }, []);
  // Forgotten, on this phone or another device: nothing is left to listen for.
  useEffect(() => {
    if (instance && choices && chosen && data && !data.phrase)
      void choose({ wakes: choices.wakes.filter((id) => id !== instance.id) });
  }, [instance, chosen, choices, data]);

  const wanted = !!instance && !!phrase && chosen && active && !paused && !choosing && !trouble;
  // Somebody speaks to Bragnan already, or it speaks: it would hear itself.
  const busy = heard || talking || speaking;

  /** After a failure: a moment without anything, then again, a few times. */
  const [waiting, setWaiting] = useState(false);
  const lost = (why: WakeTrouble) => {
    setReady(false);
    if (why !== "failed" || nextTry(failures + 1) === null) return setWake({ trouble: why });
    setWaiting(true);
    setFailures((n) => n + 1);
  };
  useEffect(() => {
    if (!waiting) return;
    const timer = setTimeout(() => setWaiting(false), nextTry(failures) ?? 0);
    return () => clearTimeout(timer);
  }, [waiting, failures]);
  // Somebody asked to try again: the count starts over.
  useEffect(() => {
    setFailures(0);
    setWaiting(false);
  }, [attempt]);

  const open = wanted && !waiting;
  useEffect(() => {
    if (!open) setReady(false);
  }, [open]);
  const kept = !!phrase && chosen;
  useEffect(() => {
    setWake({
      state: !kept
        ? "off"
        : trouble
          ? "trouble"
          : paused
            ? "paused"
            : !wanted
              ? "off"
              : !ready
                ? "starting"
                : busy
                  ? "resting"
                  : "watching",
    });
  }, [kept, trouble, paused, wanted, ready, busy]);

  // What follows is the business of the home screen, until Bragnan is at rest again.
  const talked = useRef(false);
  useEffect(() => {
    if (!heard) {
      talked.current = false;
      return;
    }
    if (talking) talked.current = true;
    else if (talked.current) return setHeard(false);
    if (talked.current) return;
    const timer = setTimeout(() => setHeard(false), NOTHING_CAME_MS);
    return () => clearTimeout(timer);
  }, [heard, talking]);

  if (!open) return null;
  return (
    <Ear
      key={instance.id}
      url={instance.url}
      hearing={!busy}
      order={
        busy ? { kind: "rest" } : { kind: "watch", lines: phrase.sounds, sensitivity: phrase.sensitivity }
      }
      onNews={(news) => {
        if (news.kind === "ready") {
          setReady(true);
          setFailures(0);
        } else if (news.kind === "failed") lost(news.old ? "old" : "failed");
        else if (news.kind === "spotted" && !heard) {
          setHeard(true);
          router.dismissTo("/chat");
          heardPhrase();
        }
      }}
      onLost={lost}
    />
  );
}
