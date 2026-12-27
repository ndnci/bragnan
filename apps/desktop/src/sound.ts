// The sound of a dictation (ADR-0206): taken from the microphone, kept in memory, given once.

/** Samples a second: what services that write a voice work with. */
export const RATE = 16000;

/** A file of sound that every service reads: 16 bits, one channel. */
export function wav(pieces: Int16Array[], rate = RATE): Uint8Array {
  const samples = pieces.reduce((n, p) => n + p.length, 0);
  const file = new DataView(new ArrayBuffer(44 + samples * 2));
  const word = (at: number, text: string) =>
    [...text].forEach((c, i) => file.setUint8(at + i, c.charCodeAt(0)));
  word(0, "RIFF");
  file.setUint32(4, 36 + samples * 2, true);
  word(8, "WAVEfmt ");
  file.setUint32(16, 16, true);
  file.setUint16(20, 1, true);
  file.setUint16(22, 1, true);
  file.setUint32(24, rate, true);
  file.setUint32(28, rate * 2, true);
  file.setUint16(32, 2, true);
  file.setUint16(34, 16, true);
  word(36, "data");
  file.setUint32(40, samples * 2, true);
  let at = 44;
  for (const piece of pieces)
    for (const sample of piece) {
      file.setInt16(at, sample, true);
      at += 2;
    }
  return new Uint8Array(file.buffer);
}

export type Sound = {
  /** The loudest it was, from 0 to 1. */
  loudest: () => number;
  /** Closes the microphone, and gives what was heard. */
  stop: () => Uint8Array;
};

/** Opens the microphone. `level` is told ten times a second how loud it is. */
export async function open(level: (now: number) => void): Promise<Sound> {
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: { channelCount: 1, echoCancellation: false, noiseSuppression: true, autoGainControl: true },
  });
  const context = new AudioContext();
  const close = () => {
    stream.getTracks().forEach((t) => t.stop());
    void context.close();
  };
  try {
    await context.audioWorklet.addModule("/dictate-tap.js");
    await context.resume();
  } catch (e) {
    close();
    throw e;
  }
  const tap = new AudioWorkletNode(context, "bragnan-dictate-tap", { numberOfOutputs: 0 });
  context.createMediaStreamSource(stream).connect(tap);
  const pieces: Int16Array[] = [];
  let loudest = 0;
  tap.port.onmessage = (e: MessageEvent<{ sound: ArrayBuffer; level: number }>) => {
    pieces.push(new Int16Array(e.data.sound));
    loudest = Math.max(loudest, e.data.level);
    level(e.data.level);
  };
  return {
    loudest: () => loudest,
    stop: () => {
      tap.port.onmessage = null;
      close();
      return wav(pieces);
    },
  };
}
