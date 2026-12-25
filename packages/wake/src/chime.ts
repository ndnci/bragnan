/** Two short notes: the phrase was heard. */
export function chime(sound: AudioContext) {
  if (sound.state !== "running") return;
  for (const [i, pitch] of [660, 990].entries()) {
    const at = sound.currentTime + i * 0.09;
    const note = sound.createOscillator();
    const loudness = sound.createGain();
    note.frequency.value = pitch;
    loudness.gain.setValueAtTime(0, at);
    loudness.gain.linearRampToValueAtTime(0.12, at + 0.015);
    loudness.gain.exponentialRampToValueAtTime(0.001, at + 0.2);
    note.connect(loudness).connect(sound.destination);
    note.start(at);
    note.stop(at + 0.22);
  }
}

/** How long they last. */
export const CHIME_MS = 320;
