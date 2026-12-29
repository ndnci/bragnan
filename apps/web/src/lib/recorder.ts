/**
 * Records the microphone for the server-side voice modes (VO-001). Recording stops when asked, at
 * the time limit, or, in a conversation, after a pause once speech was heard; the microphone is released straight
 * after, so the browser's indicator goes off. Nothing is kept here.
 */

import { Listener } from "@bragnan/client/listening";
import { MicrophoneError, openMeter, openMicrophone, type Meter } from "./microphone";
import { recorderMime } from "./voice";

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
  let cancelled = false;
  let manual = false;
  let finished = false;
  const listener = new Listener(performance.now(), pauses);

  // Listening for speech and pauses.
  const timer = window.setInterval(() => {
    if (listener.over(meter.measures() ? meter.level() : null, performance.now())) end(false, !pauses);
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
    const keep = !cancelled && (listener.heard || listener.unmeasured || manual) && parts.length > 0;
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
  // The device took the microphone back (a call, another app): what was said until then is kept.
  for (const track of stream.getAudioTracks()) track.addEventListener("ended", () => end(false, true));
  recorder.onerror = () => end(false, true);
  return { stop: () => end(false, true), cancel: () => end(true, true), meter };
}
