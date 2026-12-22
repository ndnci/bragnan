/**
 * Records the microphone for the server-side voice modes (VO-001). Recording stops when asked, at
 * the time limit, or, in a conversation, after a pause once speech was heard; the microphone is released straight
 * after, so the browser's indicator goes off. Nothing is kept here.
 */

import { MicrophoneError, openMeter, openMicrophone, type Meter } from "./microphone";
import { recorderMime } from "./voice";
import { SILENCE_LEVEL } from "./waveform";

const SPEECH_LEVEL = 0.04;
const PAUSE_MS = 1500;
const NOTHING_HEARD_MS = 8000;
/** Five minutes: a server without a graphics card still turns them into text in time. */
const MAX_MS = 300_000;

export interface Recording {
  /** Stops and hands over what was recorded. */
  stop(): void;
  /** Stops and drops it. */
  cancel(): void;
  /** The microphone's level while it records. */
  meter: Meter;
}

/**
 * Starts recording. `onDone` receives the audio, or `null` when it was cancelled or stopped by
 * itself without hearing anything (a recording stopped by the person is always handed over:
 * a quiet voice may stay under the speech level). With `pauses`, a silence ends it: nobody has to
 * press anything in a conversation. Without, a silence is only a silence.
 */
export async function record(
  onDone: (audio: Blob | null) => void,
  { pauses }: { pauses: boolean },
): Promise<Recording> {
  if (typeof MediaRecorder === "undefined" || !navigator.mediaDevices?.getUserMedia) {
    throw new MicrophoneError("unsupported");
  }
  const mime = recorderMime((m) => MediaRecorder.isTypeSupported(m));
  if (!mime) throw new MicrophoneError("unsupported");
  const stream = await openMicrophone();
  const releaseStream = () => {
    for (const track of stream.getTracks()) track.stop();
  };
  let recorder: MediaRecorder;
  let meter: Meter;
  try {
    recorder = new MediaRecorder(stream, { mimeType: mime });
    meter = openMeter(stream);
    recorder.start(250);
  } catch {
    // Whatever fails, the microphone does not stay open.
    releaseStream();
    throw new MicrophoneError("unavailable");
  }
  const parts: Blob[] = [];
  let heard = false;
  let cancelled = false;
  let manual = false;
  let finished = false;
  const started = performance.now();
  let lastSound = started;

  // Listening for speech and pauses.
  const timer = window.setInterval(() => {
    const l = meter.level();
    const now = performance.now();
    if (l > SPEECH_LEVEL) heard = true;
    if (l > SILENCE_LEVEL) lastSound = now;
    if (
      now - started > MAX_MS ||
      (pauses && heard && now - lastSound > PAUSE_MS) ||
      (pauses && !heard && now - started > NOTHING_HEARD_MS)
    ) {
      end(false, !pauses);
    }
  }, 100);

  const release = () => {
    window.clearInterval(timer);
    releaseStream();
    meter.close();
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
  return { stop: () => end(false, true), cancel: () => end(true, true), meter };
}
