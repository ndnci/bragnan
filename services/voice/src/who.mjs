// @ts-check
// Who speaks when in a recording (ADR-0226), with sherpa-onnx: a program of its own, started for each part and
// gone after it. The work does not let anything else run, and its memory is given back.
//   node who.mjs LIBRARY SEGMENTS VOICES THREADS < 16 kHz mono WAV
// It writes the turns and one print for each voice, with which the server knows a voice again in the next part.

import { createRequire } from "node:module";
import { buffer } from "node:stream/consumers";
import { samples } from "./wav.mjs";

const RATE = 16_000;
const [library = "", segments = "", voices = "", threads = "1"] = process.argv.slice(2);
const sherpa = createRequire(import.meta.url)(library);
const numThreads = Number(threads);

const sound = samples(await buffer(process.stdin));
const embedding = { model: voices, numThreads };
const diarization = new sherpa.OfflineSpeakerDiarization({
  segmentation: { pyannote: { model: segments }, numThreads },
  embedding,
  clustering: { numClusters: -1, threshold: 0.6 },
  minDurationOn: 0.3,
  minDurationOff: 0.5,
});
const extractor = new sherpa.SpeakerEmbeddingExtractor(embedding);

/** @type {Map<number, { start: number, end: number }[]>} */
const bySpeaker = new Map();
for (const { speaker, start, end } of diarization.process(sound)) {
  const turns = bySpeaker.get(speaker) ?? [];
  turns.push({ start, end });
  bySpeaker.set(speaker, turns);
}

/** @type {{ from: number, to: number, voice: number }[]} */
const turns = [];
/** @type {number[][]} */
const prints = [];
for (const own of bySpeaker.values()) {
  const stream = extractor.createStream();
  for (const { start, end } of own) {
    stream.acceptWaveform({
      sampleRate: RATE,
      samples: sound.slice(Math.floor(start * RATE), Math.floor(end * RATE)),
    });
  }
  stream.inputFinished();
  // Too short to tell one voice from another: what is said there goes to the voice beside it.
  if (!extractor.isReady(stream)) continue;
  const voice = prints.push(Array.from(extractor.compute(stream, false), (v) => Number(v.toFixed(5)))) - 1;
  for (const { start, end } of own) {
    turns.push({ from: Number(start.toFixed(2)), to: Number(end.toFixed(2)), voice });
  }
}
turns.sort((a, b) => a.from - b.from);
process.stdout.write(JSON.stringify({ turns, voices: prints }));
