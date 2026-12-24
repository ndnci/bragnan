/**
 * The microphone kept open for the phrase that wakes Bragnan (ADR-0146). The sound goes from the audio
 * thread to a worker, which says when it heard the phrase: this page never holds it, and nothing of it
 * leaves the device. Whoever opens it closes it: the browser's indicator goes off.
 */
import engine from "@bragnan/wake/engine.json";
import type { News, Order } from "@bragnan/wake/messages";
import { MicrophoneError, openMicrophone } from "./microphone";

export interface Ear {
  order: (order: Exclude<Order, { kind: "open" }>) => void;
  /** Two short notes: it heard the phrase. */
  chime: () => void;
  close: () => void;
}

/** Whether this browser can listen for the phrase at all. */
export function canWake(): boolean {
  return (
    typeof Worker !== "undefined" &&
    typeof AudioWorkletNode !== "undefined" &&
    typeof WebAssembly !== "undefined" &&
    !!navigator.mediaDevices?.getUserMedia
  );
}

/** A browser lets a page make or read sound once somebody touched it: it waits for that. */
function awake(context: AudioContext, closed: AbortSignal) {
  if (context.state === "running") return;
  const wake = () => void context.resume().catch(() => undefined);
  wake();
  for (const event of ["pointerdown", "keydown"] as const)
    window.addEventListener(event, wake, { signal: closed, capture: true });
  context.addEventListener("statechange", () => context.state === "suspended" && wake(), { signal: closed });
}

export async function openEar(onNews: (news: News) => void, onLost: () => void): Promise<Ear> {
  if (!canWake()) throw new MicrophoneError("unsupported");
  const stream = await openMicrophone();
  const closed = new AbortController();
  const files = `${process.env.NEXT_PUBLIC_BASE_PATH ?? ""}/wake/${engine.version}`;
  let context: AudioContext | null = null;
  let worker: Worker | null = null;
  const close = () => {
    closed.abort();
    for (const track of stream.getTracks()) track.stop();
    worker?.terminate();
    if (context && context.state !== "closed") void context.close();
  };
  try {
    context = new AudioContext();
    await context.audioWorklet.addModule(`${files}/tap.js`);
    worker = new Worker(`${files}/worker.js`);
    const tap = new AudioWorkletNode(context, "bragnan-tap", { numberOfOutputs: 0 });
    context.createMediaStreamSource(stream).connect(tap);
    const { port1, port2 } = new MessageChannel();
    tap.port.postMessage(port1, [port1]);
    worker.onmessage = (e: MessageEvent<News>) => onNews(e.data);
    worker.onerror = (e) => onNews({ kind: "failed", why: e.message });
    const order: Order = { kind: "open", rate: context.sampleRate, port: port2 };
    worker.postMessage(order, [port2]);
    // Unplugged, or taken back by the person in the browser.
    stream.getAudioTracks()[0]?.addEventListener("ended", onLost, { signal: closed.signal });
    awake(context, closed.signal);
  } catch (e) {
    close();
    throw e;
  }
  const [open, listener] = [context, worker];
  return {
    order: (order) => listener.postMessage(order),
    chime: () => {
      if (open.state !== "running") return;
      for (const [i, pitch] of [660, 990].entries()) {
        const at = open.currentTime + i * 0.09;
        const note = open.createOscillator();
        const loudness = open.createGain();
        note.frequency.value = pitch;
        loudness.gain.setValueAtTime(0, at);
        loudness.gain.linearRampToValueAtTime(0.12, at + 0.015);
        loudness.gain.exponentialRampToValueAtTime(0.001, at + 0.2);
        note.connect(loudness).connect(open.destination);
        note.start(at);
        note.stop(at + 0.22);
      }
    },
    close,
  };
}
