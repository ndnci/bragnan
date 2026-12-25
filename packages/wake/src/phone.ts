/**
 * The page that the phone app opens and never shows (ADR-0146): it runs the same engine as the web app. The app
 * gives it the sound of the microphone, which the page does not open itself, and it answers what `messages.ts` says.
 */
import { chime } from "./chime";
import type { News, Order } from "./messages";
import { toSamples } from "./pcm";

declare global {
  interface Window {
    ReactNativeWebView?: { postMessage(said: string): void };
    bragnan?: {
      open(rate: number): void;
      order(order: Exclude<Order, { kind: "open" }>): void;
      hear(sound: string): void;
    };
  }
}

const say = (news: News | { kind: "page" }) => window.ReactNativeWebView?.postMessage(JSON.stringify(news));

const { src } = document.currentScript as HTMLScriptElement;
const worker = new Worker(new URL("worker.js", src));
const sound = new MessageChannel();
const context = new AudioContext();
let watching = false;

worker.onmessage = ({ data }: MessageEvent<News>) => {
  // The phrase, once: what follows is for the app, which closes the microphone.
  if (data.kind === "spotted" && watching) {
    watching = false;
    worker.postMessage({ kind: "rest" } satisfies Order);
    chime(context);
  }
  say(data);
};
worker.onerror = (e) => say({ kind: "failed", why: e.message });

window.bragnan = {
  open(rate) {
    worker.postMessage({ kind: "open", rate, port: sound.port2 } satisfies Order, [sound.port2]);
  },
  order(order) {
    watching = order.kind === "watch";
    if (watching && context.state === "suspended") void context.resume().catch(() => undefined);
    worker.postMessage(order);
  },
  hear(text) {
    const samples = toSamples(text);
    sound.port1.postMessage(samples, [samples.buffer]);
  },
};
say({ kind: "page" });
