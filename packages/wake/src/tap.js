/** Hands the sound of the microphone to the worker, from the audio thread: the page never holds it. */
const SAMPLES = 2048;

class Tap extends AudioWorkletProcessor {
  constructor() {
    super();
    this.at = 0;
    this.block = new Float32Array(SAMPLES);
    this.port.onmessage = (e) => (this.to = e.data);
  }

  process([input]) {
    const samples = input[0];
    if (!samples || !this.to) return true;
    for (const x of samples) {
      this.block[this.at++] = x;
      if (this.at < SAMPLES) continue;
      this.to.postMessage(this.block, [this.block.buffer]);
      this.block = new Float32Array(SAMPLES);
      this.at = 0;
    }
    return true;
  }
}

registerProcessor("bragnan-tap", Tap);
