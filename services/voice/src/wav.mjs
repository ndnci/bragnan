// @ts-check
// The sound of a WAV file, 16 bits and one channel, as ffmpeg writes it to a pipe (without the sizes).

/**
 * @param {Buffer} wav
 * @returns {Float32Array} from -1 to 1
 */
export function samples(wav) {
  let at = 12;
  while (at + 8 <= wav.length) {
    const size = wav.readUInt32LE(at + 4);
    if (wav.toString("latin1", at, at + 4) === "data") {
      const from = at + 8;
      const out = new Float32Array(Math.floor(Math.min(size, wav.length - from) / 2));
      for (let i = 0; i < out.length; i++) out[i] = wav.readInt16LE(from + i * 2) / 32_768;
      return out;
    }
    at += 8 + size + (size % 2);
  }
  throw new Error("this is not a WAV file");
}
