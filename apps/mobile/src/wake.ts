/**
 * Whether this phone listens for the phrase that wakes Bragnan (ADR-0146), and what it is doing about it. The
 * phrase belongs to the person, on the instance; listening belongs to the phone, while the app is on its screen.
 */
import { useSyncExternalStore } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CHIME_MS } from "@bragnan/wake";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "./state";

export type WakeState = "off" | "starting" | "watching" | "resting" | "paused" | "trouble";
export type WakeTrouble = "denied" | "old" | "failed";

const START = {
  state: "off" as WakeState,
  trouble: null as WakeTrouble | null,
  /** Stopped by the person, until they start it again or open the app again. */
  paused: false,
  /** The phrase is being chosen: that sheet has the microphone. */
  choosing: false,
  /** Somebody speaks to Bragnan. */
  talking: false,
  /** Counts the times the phrase was heard, and those somebody asked to try again. */
  heard: 0,
  attempt: 0,
};
type Now = typeof START;

let now: Now = START;
const listeners = new Set<() => void>();

export function setWake(change: Partial<Now>) {
  now = { ...now, ...change };
  listeners.forEach((l) => l());
}
export const listenAgain = () => setWake({ paused: false, trouble: null, attempt: now.attempt + 1 });

export function useWake(): Now {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => now,
  );
}

let release: (() => Promise<void>) | null = null;
let notes: Promise<unknown> = Promise.resolve();

/** Keeps the way to close the microphone; what it gives does it, once. */
export function holdMicrophone(close: () => Promise<void>): () => Promise<void> {
  let closing: Promise<void> | null = null;
  const once = () => {
    closing ??= close().finally(() => {
      if (release === once) release = null;
    });
    return closing;
  };
  release = once;
  return once;
}

/** The phrase was heard: what follows waits for the two notes that say so. */
export function heardPhrase() {
  notes = new Promise((done) => setTimeout(done, CHIME_MS));
  setWake({ heard: now.heard + 1 });
}

/** Gives the microphone back to who speaks: a phone has one for everybody. */
export async function quiet(): Promise<void> {
  await Promise.all([release?.(), notes]);
}

const key = (instance: string | undefined) => ["wake", instance];

/** The phrase; nothing in the demo, nor on an instance that does not know this yet. */
export function useWakePhrase() {
  const api = useApi();
  const { instance, demo } = useApp();
  return useQuery({
    queryKey: key(instance?.id),
    enabled: !!instance && !demo,
    staleTime: 60_000,
    queryFn: () => unwrap(api.GET("/api/v1/voice/wake")),
  });
}

export function useSaveWakePhrase() {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["WakePhrase"]) => unwrap(api.PUT("/api/v1/voice/wake", { body })),
    onSuccess: (w) => qc.setQueryData(key(instance?.id), w),
  });
}

export function useForgetWakePhrase() {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/v1/voice/wake")),
    onSuccess: () => qc.invalidateQueries({ queryKey: key(instance?.id) }),
  });
}
