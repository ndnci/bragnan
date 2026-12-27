/**
 * Hands the sound of the microphone to the band of a dictation (ADR-0206), from the audio thread: 16,000 samples a
 * second, 16 bits, one channel, in pieces of a tenth of a second, with how loud each is.
 */
const RATE = 16000;
const PIECE = RATE / 10;

class DictateTap extends AudioWorkletProcessor {
  constructor() {
    super();
    /** Samples of the microphone for one of ours. */
    this.step = sampleRate / RATE;
    this.sum = 0;
    this.taken = 0;
    this.due = this.step;
    this.piece = new Int16Array(PIECE);
    this.at = 0;
    this.energy = 0;
  }

  process([input]) {
    const samples = input[0];
    if (!samples) return true;
    // Each of ours is the mean of those it stands for: what is too high to be kept does not fold back.
    for (const x of samples) {
      this.sum += x;
      this.taken += 1;
      this.due -= 1;
      if (this.due > 0) continue;
      this.due += this.step;
      this.push(this.sum / this.taken);
      this.sum = 0;
      this.taken = 0;
    }
    return true;
  }

  push(x) {
    const kept = Math.max(-1, Math.min(1, x));
    this.energy += kept * kept;
    this.piece[this.at++] = kept * 0x7fff;
    if (this.at < PIECE) return;
    this.port.postMessage({ sound: this.piece.buffer, level: Math.sqrt(this.energy / PIECE) }, [
      this.piece.buffer,
    ]);
    this.piece = new Int16Array(PIECE);
    this.at = 0;
    this.energy = 0;
  }
}

registerProcessor("bragnan-dictate-tap", DictateTap);
