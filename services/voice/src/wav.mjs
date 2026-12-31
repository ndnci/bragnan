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

/**
 * The other way round, for a program that reads files.
 * @param {Float32Array} sound from -1 to 1, 16 kHz, one channel
 * @returns {Buffer}
 */
export function wavOf(sound) {
  const wav = Buffer.alloc(44 + sound.length * 2);
  wav.write("RIFF", 0, "latin1");
  wav.writeUInt32LE(36 + sound.length * 2, 4);
  wav.write("WAVEfmt ", 8, "latin1");
  wav.writeUInt32LE(16, 16);
  wav.writeUInt16LE(1, 20);
  wav.writeUInt16LE(1, 22);
  wav.writeUInt32LE(16_000, 24);
  wav.writeUInt32LE(32_000, 28);
  wav.writeUInt16LE(2, 32);
  wav.writeUInt16LE(16, 34);
  wav.write("data", 36, "latin1");
  wav.writeUInt32LE(sound.length * 2, 40);
  sound.forEach((v, i) =>
    wav.writeInt16LE(Math.max(-32_768, Math.min(32_767, Math.round(v * 32_768))), 44 + i * 2),
  );
  return wav;
}
