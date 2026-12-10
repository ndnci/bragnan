/**
 * Records the microphone for the server-side voice modes (VO-001). Recording stops when asked,
 * after a pause once speech was heard, or at the time limit; the microphone is released straight
 * after, so the browser's indicator goes off. Nothing is kept here.
 */

import { level, recorderMime } from "./voice";

const SPEECH_LEVEL = 0.04;
const SILENCE_LEVEL = 0.02;
const PAUSE_MS = 1500;
const NOTHING_HEARD_MS = 8000;
const MAX_MS = 120_000;

export interface Recording {
  /** Stops and hands over what was recorded. */
  stop(): void;
  /** Stops and drops it. */
  cancel(): void;
}

export class MicrophoneError extends Error {
  constructor(readonly reason: "unsupported" | "denied" | "unavailable") {
    super(reason);
  }
}

/**
 * Starts recording. `onDone` receives the audio, or `null` when it was cancelled or stopped by
 * itself without hearing anything (a recording stopped by the person is always handed over:
 * a quiet voice may stay under the speech level).
 */
export async function record(onDone: (audio: Blob | null) => void): Promise<Recording> {
  if (typeof MediaRecorder === "undefined" || !navigator.mediaDevices?.getUserMedia) {
    throw new MicrophoneError("unsupported");
  }
  const mime = recorderMime((m) => MediaRecorder.isTypeSupported(m));
  if (!mime) throw new MicrophoneError("unsupported");
  let stream: MediaStream;
  try {
    stream = await navigator.mediaDevices.getUserMedia({
      audio: { echoCancellation: true, noiseSuppression: true },
    });
  } catch (e) {
    throw new MicrophoneError(
      e instanceof DOMException && e.name === "NotAllowedError" ? "denied" : "unavailable",
    );
  }
  const recorder = new MediaRecorder(stream, { mimeType: mime });
  const parts: Blob[] = [];
  let heard = false;
  let cancelled = false;
  let manual = false;
  let finished = false;
  const started = performance.now();
  let lastSound = started;

  // Listening for speech and pauses.
  const context = new AudioContext();
  const analyser = context.createAnalyser();
  analyser.fftSize = 1024;
  context.createMediaStreamSource(stream).connect(analyser);
  const frame = new Uint8Array(analyser.fftSize);
  const timer = window.setInterval(() => {
    analyser.getByteTimeDomainData(frame);
    const l = level(frame);
    const now = performance.now();
    if (l > SPEECH_LEVEL) heard = true;
    if (l > SILENCE_LEVEL) lastSound = now;
    if (
      now - started > MAX_MS ||
      (heard && now - lastSound > PAUSE_MS) ||
      (!heard && now - started > NOTHING_HEARD_MS)
    ) {
      end(false, false);
    }
  }, 100);

  const release = () => {
    window.clearInterval(timer);
    for (const track of stream.getTracks()) track.stop();
    void context.close();
  };
  recorder.ondataavailable = (e) => {
    if (e.data.size > 0) parts.push(e.data);
  };
  recorder.onstop = () => {
    release();
    const keep = !cancelled && (heard || manual) && parts.length > 0;
    onDone(keep ? new Blob(parts, { type: mime.split(";")[0] }) : null);
  };
  const end = (cancel: boolean, byPerson: boolean) => {
    if (finished) return;
    finished = true;
    cancelled = cancel;
    manual = byPerson;
    if (recorder.state !== "inactive") recorder.stop();
    else release();
  };
  recorder.start(250);
  return { stop: () => end(false, true), cancel: () => end(true, true) };
}
