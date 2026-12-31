/**
 * Records the microphone for the server-side voice modes (VO-001). Recording stops when asked, at
 * the time limit, or, in a conversation, after a pause once speech was heard; the microphone is released straight
 * after, so the browser's indicator goes off. Nothing is kept here.
 */

import { Cutter, Listener } from "@bragnan/client/listening";
import { MicrophoneError, openMeter, openMicrophone, type Meter } from "./microphone";
import { recorderMime } from "./voice";

export interface Recording {
  /** Stops and hands over what was recorded. */
  stop(): void;
  /** Stops and drops it. */
  cancel(): void;
  /** The microphone's level while it records. */
  meter: Meter;
  /** What is recorded of the piece under way, to look at its words before it ends; null when there is nothing new. */
  soFar(): Blob | null;
}

/**
 * Starts recording. A long recording is handed over in pieces, cut where the person pauses, while it goes on: `onPiece`
 * receives each, in order, and `onDone` follows the last one. A piece without a sound is not handed over; nothing is when
 * the recording is cancelled, or stopped by itself without hearing anything (one stopped by the person always is: a
 * quiet voice may stay under the speech level). With `pauses`, a silence ends it: nobody has to press anything in a
 * conversation. Without, a silence is only a silence.
 */
export async function record(
  { onPiece, onDone }: { onPiece: (audio: Blob) => void; onDone: () => void },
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
  let cancelled = false;
  let finished = false;
  let handed = 0;

  /** A recorder of its own for each piece: each is a whole file, read without the others. */
  const begin = () => {
    const recorder = new MediaRecorder(stream, { mimeType: mime });
    const parts: Blob[] = [];
    const over = new Promise<Blob | null>((resolve) => {
      recorder.ondataavailable = (e) => {
        if (e.data.size > 0) parts.push(e.data);
      };
      recorder.onstop = () =>
        resolve(parts.length > 0 ? new Blob(parts, { type: mime.split(";")[0] }) : null);
    });
    recorder.onerror = () => end(false, true);
    recorder.start(250);
    let seen = 0;
    return {
      /** Ends it, and gives its sound. */
      close: () => {
        if (recorder.state !== "inactive") recorder.stop();
        return over;
      },
      soFar: () => {
        if (parts.length === seen) return null;
        seen = parts.length;
        return new Blob(parts, { type: mime.split(";")[0] });
      },
    };
  };

  let piece: ReturnType<typeof begin>;
  let meter: Meter;
  try {
    piece = begin();
    meter = openMeter(stream);
  } catch {
    // Whatever fails, the microphone does not stay open.
    releaseStream();
    throw new MicrophoneError("unavailable");
  }
  const listener = new Listener(performance.now(), pauses);
  const cutter = new Cutter(performance.now());
  /** The pieces in their order, whatever time each takes to close. */
  let line = Promise.resolve();
  const hand = (sound: Promise<Blob | null>, keep: () => boolean) => {
    line = line.then(async () => {
      const audio = await sound;
      if (!audio || cancelled || !keep()) return;
      handed++;
      onPiece(audio);
    });
  };

  const cut = () => {
    const { sound } = cutter;
    cutter.restart(performance.now());
    let following: typeof piece;
    try {
      // First the piece that follows: nothing is lost between them, and if it does not open, this one goes on.
      following = begin();
    } catch {
      return;
    }
    hand(piece.close(), () => sound);
    piece = following;
  };

  // Listening for speech and pauses.
  const timer = window.setInterval(() => {
    const [level, now] = [meter.measures() ? meter.level() : null, performance.now()];
    if (listener.over(level, now)) end(false, !pauses);
    else if (cutter.over(level, now)) cut();
  }, 100);

  function end(cancel: boolean, byPerson: boolean) {
    if (finished) return;
    finished = true;
    cancelled = cancel;
    window.clearInterval(timer);
    const { sound } = cutter;
    const any = listener.heard || listener.unmeasured || byPerson;
    // The only piece is kept however quiet it is.
    hand(piece.close(), () => any && (sound || handed === 0));
    void line.then(() => {
      releaseStream();
      meter.close();
      onDone();
    });
  }
  // The device took the microphone back (a call, another app): what was said until then is kept.
  for (const track of stream.getAudioTracks()) track.addEventListener("ended", () => end(false, true));
  return {
    stop: () => end(false, true),
    cancel: () => end(true, true),
    meter,
    // A silence has no words, and a model may invent some.
    soFar: () => (finished || !cutter.sound ? null : piece.soFar()),
  };
}
