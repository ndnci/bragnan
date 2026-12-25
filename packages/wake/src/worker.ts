/**
 * Listens for the phrase, in a worker of its own: the engine is given the sound of the microphone and
 * nothing it hears leaves this file but what `messages.ts` says. It runs under a policy of its own
 * (apps/web/src/proxy.ts): it may run its engine and read its files, and reach nothing else.
 */
import engine from "../engine.json";
import type { News, Order } from "./messages";
import { keywordsOf, type Sensitivity } from "./phrase";
import { Utterances } from "./utterances";

interface Stream {
  acceptWaveform(rate: number, samples: Float32Array): void;
  inputFinished(): void;
  free(): void;
}
interface Decoder<R> {
  createStream(): Stream;
  isReady(s: Stream): boolean;
  decode(s: Stream): void;
  reset(s: Stream): void;
  getResult(s: Stream): R;
  free(): void;
}
interface Runtime {
  FS: { writeFile(path: string, data: Uint8Array): void };
}
/** What scripts/build.mjs puts in front of this file, from the package of the engine. */
declare const Module: (options: object) => Promise<unknown>;
declare const kws: { createKws(m: Runtime, config: object): Decoder<{ keyword: string }> };
declare const asr: { createOnlineRecognizer(m: Runtime, config: object): Decoder<{ tokens: string[] }> };

const FEATURES = { samplingRate: 16000, sampleRate: 16000, featureDim: 80 };
/** The engine hears the end of a phrase in the silence that follows it. */
const TAIL_S = 0.5;
/** A stream that never ends grows: it is begun again in a silence. */
const FRESH_MS = 5 * 60_000;

const tell = (news: News) => postMessage(news);

let runtime: Runtime | null = null;
let recognizer: Decoder<{ tokens: string[] }> | null = null;
let spotter: { decoder: Decoder<{ keyword: string }>; stream: Stream; since: number } | null = null;
let mode: Exclude<Order["kind"], "open"> = "rest";
let rate = 48000;
let cut = new Utterances(rate);
let talking = false;
/** The phrase was heard since the last thing said. */
let spotted = false;

function model() {
  const f = (name: string) => `/${name}`;
  return {
    transducer: { encoder: f("encoder.onnx"), decoder: f("decoder.onnx"), joiner: f("joiner.onnx") },
    paraformer: { encoder: "", decoder: "" },
    zipformer2Ctc: { model: "" },
    nemoCtc: { model: "" },
    toneCtc: { model: "" },
    tokens: f("tokens.txt"),
    provider: "cpu",
    modelType: "",
    numThreads: 1,
    debug: 0,
    modelingUnit: "",
    bpeVocab: "",
  };
}

/** A few instructions of those the engine is made of: Chrome has them since 91 and Safari since 16.4. */
// prettier-ignore
const PROBE = [
  0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 123, 3, 2, 1, 0, 10, 10, 1, 8, 0, 65, 0, 253, 15, 253, 98, 11,
];
function canRun() {
  try {
    return !!new WebAssembly.Module(Uint8Array.from(PROBE));
  } catch {
    return false;
  }
}

async function load() {
  const file = async (name: string) => {
    const r = await fetch(name);
    if (!r.ok) throw new Error(`${name}: ${r.status}`);
    return new Uint8Array(await r.arrayBuffer());
  };
  const names = Object.keys(engine.model.files);
  const [wasmBinary, ...data] = await Promise.all(["engine.wasm", ...names].map(file));
  const loaded = {} as Runtime;
  const quiet = () => undefined;
  await Module(Object.assign(loaded, { wasmBinary, print: quiet, printErr: quiet }));
  names.forEach((name, i) => loaded.FS.writeFile(`/${name}`, data[i]!));
  runtime = loaded;
}

/** The sounds of one thing that was said. */
function sounds(said: Float32Array): string {
  recognizer ??= asr.createOnlineRecognizer(runtime!, {
    featConfig: FEATURES,
    modelConfig: model(),
    decodingMethod: "modified_beam_search",
    maxActivePaths: 4,
    enableEndpoint: 0,
    rule1MinTrailingSilence: 2.4,
    rule2MinTrailingSilence: 1.2,
    rule3MinUtteranceLength: 20,
    hotwordsFile: "",
    hotwordsScore: 1.5,
    ctcFstDecoderConfig: { graph: "", maxActive: 3000 },
    ruleFsts: "",
    ruleFars: "",
  });
  const s = recognizer.createStream();
  s.acceptWaveform(rate, said);
  s.acceptWaveform(rate, new Float32Array(Math.round(rate * TAIL_S)));
  s.inputFinished();
  while (recognizer.isReady(s)) recognizer.decode(s);
  const { tokens } = recognizer.getResult(s);
  s.free();
  return tokens
    .map((t) => t.trim())
    .filter(Boolean)
    .join(" ");
}

function lookFor(lines: string[], sensitivity: Sensitivity) {
  letGo();
  const keywords = keywordsOf(lines, sensitivity);
  if (!keywords) return;
  const decoder = kws.createKws(runtime!, {
    featConfig: FEATURES,
    modelConfig: model(),
    maxActivePaths: 4,
    numTrailingBlanks: 1,
    keywordsScore: 1,
    keywordsThreshold: 0.25,
    keywords,
  });
  spotter = { decoder, stream: decoder.createStream(), since: performance.now() };
}

function letGo() {
  spotter?.stream.free();
  spotter?.decoder.free();
  spotter = null;
}

function spot(samples: Float32Array) {
  if (!spotter) return;
  const { decoder, stream } = spotter;
  stream.acceptWaveform(rate, samples);
  while (decoder.isReady(stream)) {
    decoder.decode(stream);
    const { keyword } = decoder.getResult(stream);
    if (!keyword) continue;
    decoder.reset(stream);
    spotted = true;
    tell({ kind: "spotted", line: Number(keyword.replace(/^\D+/, "")) || 0 });
  }
  if (!cut.talking && performance.now() - spotter.since > FRESH_MS) {
    stream.free();
    spotter = { decoder, stream: decoder.createStream(), since: performance.now() };
  }
}

function hear(samples: Float32Array) {
  if (mode === "rest" || !runtime) return;
  spot(samples);
  const all = cut.feed(samples);
  if (mode === "watch") return;
  if (cut.talking !== talking) tell({ kind: "talking", now: (talking = cut.talking) });
  for (const said of all) {
    tell({ kind: "said", sounds: sounds(said), spotted });
    spotted = false;
  }
}

function obey(order: Order) {
  if (order.kind === "open") {
    if (!canRun()) return tell({ kind: "failed", why: "WebAssembly", old: true });
    rate = order.rate;
    order.port.onmessage = (e: MessageEvent<Float32Array>) => guarded(() => hear(e.data));
    load().then(() => tell({ kind: "ready", model: engine.model.id }), failed);
    return;
  }
  mode = order.kind;
  cut = new Utterances(rate);
  talking = spotted = false;
  if (order.kind === "try" || order.kind === "watch") lookFor(order.lines, order.sensitivity);
  else letGo();
}

function failed(e: unknown) {
  mode = "rest";
  tell({ kind: "failed", why: e instanceof Error ? e.message : String(e) });
}

function guarded(work: () => void) {
  try {
    work();
  } catch (e) {
    failed(e);
  }
}

onmessage = (e: MessageEvent<Order>) => guarded(() => obey(e.data));
