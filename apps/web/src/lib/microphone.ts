/**
 * The microphone and its level, for the recorder (server voice) and beside the browser's own
 * recognition, which gives no level. Whoever opens it closes it: the browser's indicator goes off.
 */

import { voiceBands } from "@bragnan/client/waveform";
import { level } from "./voice";

export class MicrophoneError extends Error {
  constructor(readonly reason: "unsupported" | "denied" | "unavailable") {
    super(reason);
  }
}

export async function openMicrophone(): Promise<MediaStream> {
  if (!navigator.mediaDevices?.getUserMedia) throw new MicrophoneError("unsupported");
  try {
    return await navigator.mediaDevices.getUserMedia({
      audio: { echoCancellation: true, noiseSuppression: true },
    });
  } catch (e) {
    throw new MicrophoneError(
      e instanceof DOMException && e.name === "NotAllowedError" ? "denied" : "unavailable",
    );
  }
}

/** Reads how loud the microphone is right now. Everything is 0 once closed. */
export interface Meter {
  /** The level (0 to 1) over the last hundredths of a second. */
  level(): number;
  /** The energy of each band of the voice, low to high. */
  bands(out: Float32Array): void;
  close(): void;
}

export function openMeter(stream: MediaStream): Meter {
  const context = new AudioContext();
  const analyser = context.createAnalyser();
  analyser.fftSize = 2048;
  // From a whisper to a raised voice: wider than the default, which is full at once.
  analyser.minDecibels = -80;
  analyser.maxDecibels = -15;
  // The bars are smoothed where they are drawn.
  analyser.smoothingTimeConstant = 0.3;
  context.createMediaStreamSource(stream).connect(analyser);
  // Opened without a click (a conversation that goes on), it may start suspended.
  if (context.state === "suspended") void context.resume().catch(() => undefined);
  const samples = new Uint8Array(analyser.fftSize);
  const spectrum = new Uint8Array(analyser.frequencyBinCount);
  let open = true;
  return {
    level() {
      if (!open || context.state !== "running") return 0;
      analyser.getByteTimeDomainData(samples);
      return level(samples);
    },
    bands(out) {
      if (!open) return void out.fill(0);
      analyser.getByteFrequencyData(spectrum);
      voiceBands(spectrum, context.sampleRate / analyser.fftSize, out);
    },
    close() {
      if (!open) return;
      open = false;
      void context.close();
    },
  };
}

/**
 * Whether the microphone can be read beside the browser's speech recognition. On phones and in
 * Safari a second capture can silence the recognition: the words matter more than the waves.
 * `userAgentData` exists in Chromium browsers only, which share the microphone on a computer.
 */
export function canMeterRecognition(nav: { userAgentData?: { mobile: boolean } }): boolean {
  return nav.userAgentData !== undefined && !nav.userAgentData.mobile;
}
