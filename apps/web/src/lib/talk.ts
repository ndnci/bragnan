/**
 * A talk in real time (ADR-0203): the microphone goes to the server as it hears, the voice comes back as it is made
 * and is played at once, and what is left of it is dropped as soon as the person speaks. The server holds the
 * connection with the service: no key comes here.
 */
import type { Schemas } from "@bragnan/sdk";
import { MicrophoneError, openMicrophone } from "./microphone";

export type TalkEvent = Schemas["TalkEvent"];
export type TalkEnded = Schemas["Ended"];

/** Samples a second, both ways. */
const RATE = 24_000;
/** How long a piece of sound waits before it is played: the next one has the time to come. */
const AHEAD = 0.06;

export interface TalkRequest {
  run: string;
  request: string;
  state: "working" | "waits" | "done" | "failed";
}

/** What the person said, and what was answered to it. */
export interface TalkTurn {
  turn: number;
  said: string;
  saying: string;
  requests: TalkRequest[];
}

function changed(turns: TalkTurn[], at: number, change: (turn: TalkTurn) => TalkTurn): TalkTurn[] {
  if (turns.some((t) => t.turn === at)) return turns.map((t) => (t.turn === at ? change(t) : t));
  const turn = change({ turn: at, said: "", saying: "", requests: [] });
  return [...turns, turn].sort((a, b) => a.turn - b.turn);
}

function stateOf(turns: TalkTurn[], run: string, state: TalkRequest["state"]): TalkTurn[] {
  return turns.map((t) =>
    t.requests.some((r) => r.run === run)
      ? { ...t, requests: t.requests.map((r) => (r.run === run ? { ...r, state } : r)) }
      : t,
  );
}

/** What is on the screen once this happened. What the person said is often written down once the answer has begun. */
export function told(turns: TalkTurn[], event: TalkEvent): TalkTurn[] {
  switch (event.type) {
    case "said":
      return changed(turns, event.turn, (t) => ({
        ...t,
        said: event.whole ? event.text : t.said + event.text,
      }));
    case "saying":
      return changed(turns, event.turn, (t) => ({ ...t, saying: t.saying + event.text }));
    case "asked":
      return changed(turns, event.turn, (t) => ({
        ...t,
        requests: [...t.requests, { run: event.run_id, request: event.request, state: "working" }],
      }));
    case "waits":
      return stateOf(turns, event.run_id, event.waits ? "waits" : "working");
    case "done":
      return stateOf(turns, event.run_id, event.succeeded ? "done" : "failed");
    default:
      return turns;
  }
}

/** Plays what comes, one piece after the other. */
export class TalkPlayer {
  private next = 0;
  private playing = new Set<AudioBufferSourceNode>();

  constructor(
    private context: AudioContext,
    private onSpeaking: (speaking: boolean) => void,
  ) {}

  play(sound: ArrayBuffer) {
    const samples = new DataView(sound);
    const length = sound.byteLength >> 1;
    if (!length) return;
    const piece = this.context.createBuffer(1, length, RATE);
    const channel = piece.getChannelData(0);
    for (let i = 0; i < length; i++) channel[i] = samples.getInt16(i * 2, true) / 0x8000;
    const source = this.context.createBufferSource();
    source.buffer = piece;
    source.connect(this.context.destination);
    const now = this.context.currentTime;
    if (this.next < now) this.next = now + AHEAD;
    source.start(this.next);
    this.next += piece.duration;
    if (!this.playing.size) this.onSpeaking(true);
    this.playing.add(source);
    source.onended = () => {
      if (this.playing.delete(source) && !this.playing.size) this.onSpeaking(false);
    };
  }

  /** Falls silent; what was not played, in milliseconds. */
  drop(): number {
    const left = Math.max(0, this.next - this.context.currentTime);
    this.next = 0;
    if (!this.playing.size) return 0;
    for (const source of this.playing) {
      source.onended = null;
      source.stop();
    }
    this.playing.clear();
    this.onSpeaking(false);
    return Math.round(left * 1000);
  }
}

export interface TalkHandlers {
  onEvent: (event: TalkEvent) => void;
  /** How loud the person is, 0 to 1, ten times a second. */
  onLevel: (level: number) => void;
  onSpeaking: (speaking: boolean) => void;
  /** The connection is over without the server having said why. */
  onLost: () => void;
}

export interface Talk {
  mute: (muted: boolean) => void;
  /** Sends a picture of what the person shows: JPEG, in base64. */
  show: (jpeg: string) => void;
  /** Ends it. Nothing is told any more. */
  close: () => void;
}

/** Whether this browser can hold a talk at all. */
export function canTalk(): boolean {
  return (
    typeof WebSocket !== "undefined" &&
    typeof AudioWorkletNode !== "undefined" &&
    !!navigator.mediaDevices?.getUserMedia
  );
}

/** Opens the microphone, then the talk whose ticket `begin` gets. Called from a click: a browser plays sound then. */
export async function openTalk(begin: () => Promise<string>, handlers: TalkHandlers): Promise<Talk> {
  if (!canTalk()) throw new MicrophoneError("unsupported");
  const context = new AudioContext();
  const over = new AbortController();
  let stream: MediaStream | null = null;
  let socket: WebSocket | null = null;
  const close = () => {
    if (over.signal.aborted) return;
    over.abort();
    for (const track of stream?.getTracks() ?? []) track.stop();
    if (socket && socket.readyState < WebSocket.CLOSING) socket.close();
    void context.close();
  };
  try {
    // Before the ticket, which waits a minute only: the person may take longer to allow the microphone.
    stream = await openMicrophone();
    await context.audioWorklet.addModule(`${process.env.NEXT_PUBLIC_BASE_PATH ?? ""}/talk-tap.js`);
    if (context.state === "suspended") void context.resume().catch(() => undefined);
    const url = new URL(`/api/v1/voice/talks/${await begin()}`, window.location.href);
    url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
    const line = new WebSocket(url);
    socket = line;
    line.binaryType = "arraybuffer";
    const player = new TalkPlayer(context, handlers.onSpeaking);
    let ready = false;
    let said = false;
    line.addEventListener(
      "message",
      (e: MessageEvent<ArrayBuffer | string>) => {
        if (typeof e.data !== "string") return player.play(e.data);
        const event = JSON.parse(e.data) as TalkEvent;
        if (event.type === "ready") ready = true;
        if (event.type === "heard") line.send(JSON.stringify({ type: "unplayed", ms: player.drop() }));
        if (event.type === "ended") {
          said = true;
          player.drop();
        }
        handlers.onEvent(event);
      },
      { signal: over.signal },
    );
    line.addEventListener("close", () => !said && handlers.onLost(), { signal: over.signal });
    const tap = new AudioWorkletNode(context, "bragnan-talk-tap", { numberOfOutputs: 0 });
    tap.port.onmessage = (e: MessageEvent<{ sound: ArrayBuffer; level: number }>) => {
      if (over.signal.aborted) return;
      handlers.onLevel(e.data.level);
      if (ready && line.readyState === WebSocket.OPEN) line.send(e.data.sound);
    };
    context.createMediaStreamSource(stream).connect(tap);
    // Unplugged, or taken back by the person in the browser.
    stream.getAudioTracks()[0]?.addEventListener("ended", handlers.onLost, { signal: over.signal });
  } catch (e) {
    close();
    throw e;
  }
  const microphone = stream;
  const line = socket;
  return {
    show: (jpeg) => {
      // One that waits is enough: on a slow connection, the voice goes first.
      if (line.readyState === WebSocket.OPEN && line.bufferedAmount < 256 * 1024)
        line.send(JSON.stringify({ type: "shown", jpeg }));
    },
    // A track that is off gives silence: the service still hears that nobody speaks.
    mute: (muted) => microphone.getAudioTracks().forEach((track) => (track.enabled = !muted)),
    close,
  };
}
