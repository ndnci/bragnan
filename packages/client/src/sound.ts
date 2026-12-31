/** A recorded sound cut into smaller ones, for the web and the phone. Pure: samples between -1 and 1, one voice. */

/** What is measured at once: long enough to be a silence, short enough to be found between two words. */
const WINDOW_S = 0.1;
/** How far from an even cut a silence is looked for, as a part of a piece. */
const AROUND = 0.3;

/** Where to cut so that no part is much longer than `seconds`: in the quietest moment near each even cut. */
export function quietCuts(samples: Float32Array, rate: number, seconds: number): number[] {
  const parts = Math.ceil(samples.length / (rate * seconds));
  const each = samples.length / parts;
  const width = Math.max(1, Math.round(rate * WINDOW_S));
  const cuts: number[] = [];
  for (let n = 1; n < parts; n++) {
    const last = Math.min(samples.length - width, Math.round(each * (n + AROUND)));
    let best = Math.round(each * n);
    let least = Infinity;
    for (let from = Math.round(each * (n - AROUND)); from <= last; from += Math.ceil(width / 2)) {
      let loud = 0;
      for (let i = from; i < from + width; i++) loud += samples[i]! ** 2;
      if (loud < least) [least, best] = [loud, from + (width >> 1)];
    }
    cuts.push(best);
  }
  return cuts;
}

/** The samples as a WAV file, 16 bits. */
export function wavOf(samples: Float32Array, rate: number): ArrayBuffer {
  const file = new ArrayBuffer(44 + samples.length * 2);
  const v = new DataView(file);
  const word = (at: number, text: string) => {
    for (let i = 0; i < text.length; i++) v.setUint8(at + i, text.charCodeAt(i));
  };
  word(0, "RIFF");
  v.setUint32(4, 36 + samples.length * 2, true);
  word(8, "WAVEfmt ");
  v.setUint32(16, 16, true);
  // Plain samples, one voice.
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
  v.setUint32(24, rate, true);
  v.setUint32(28, rate * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  word(36, "data");
  v.setUint32(40, samples.length * 2, true);
  samples.forEach((s, i) => v.setInt16(44 + i * 2, Math.round(Math.max(-1, Math.min(1, s)) * 32767), true));
  return file;
}
