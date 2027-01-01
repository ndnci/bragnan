// @ts-check
// Writes speech down with Parakeet and sherpa-onnx (ADR-0287): a program of its own, which keeps the model until it is
// told to stop, so that its memory is given back whole. It is asked by messages: { id, sound } gives { id, text, segments }.
//   node hear.mjs LIBRARY DIR THREADS

import { createRequire } from "node:module";
import path from "node:path";
import { segmentsOf } from "./turns.mjs";

const RATE = 16_000;
const [library = "", dir = "", threads = "1"] = process.argv.slice(2);
const sherpa = createRequire(import.meta.url)(library);
const file = (/** @type {string} */ name) => path.join(dir, name);
const recognizer = new sherpa.OfflineRecognizer({
  featConfig: { sampleRate: RATE, featureDim: 80 },
  modelConfig: {
    transducer: { encoder: file("encoder.onnx"), decoder: file("decoder.onnx"), joiner: file("joiner.onnx") },
    tokens: file("tokens.txt"),
    numThreads: Number(threads),
    provider: "cpu",
    modelType: "nemo_transducer",
  },
});

process.on("message", (/** @type {{ id: number, sound: Float32Array }} */ { id, sound }) => {
  try {
    const stream = recognizer.createStream();
    stream.acceptWaveform({ sampleRate: RATE, samples: sound });
    recognizer.decode(stream);
    const { text, tokens, timestamps } = recognizer.getResult(stream);
    process.send?.({ id, text, segments: segmentsOf(tokens, timestamps, sound.length / RATE) });
  } catch (e) {
    process.send?.({ id, error: e instanceof Error ? e.message : String(e) });
  }
});
// The service is gone: so is this.
process.on("disconnect", () => process.exit(0));
process.send?.({ ready: true });
