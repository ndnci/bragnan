# The model that hears the phrase

`sherpa-onnx-kws-zipformer-zh-en-3M-2025-12-20`, by the authors of [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx),
under the Apache License 2.0. It turns speech into the sounds of English and Chinese; Bragnan looks for the sounds of the
person's phrase in them ([ADR-0146](../../../docs/architecture/adr/0146-a-phrase-that-wakes-bragnan.md)).

From the release [`kws-models`](https://github.com/k2-fsa/sherpa-onnx/releases/tag/kws-models),
`sherpa-onnx-kws-zipformer-zh-en-3M-2025-12-20.tar.bz2`, unchanged but renamed:

| Here | There |
|---|---|
| `encoder.onnx` | `encoder-epoch-13-avg-2-chunk-16-left-64.int8.onnx` |
| `decoder.onnx` | `decoder-epoch-13-avg-2-chunk-16-left-64.onnx` |
| `joiner.onnx` | `joiner-epoch-13-avg-2-chunk-16-left-64.int8.onnx` |
| `tokens.txt` | `tokens.txt` |

`../engine.json` has the SHA-256 of each; the build refuses any other file. Another model writes other sounds: its `id`
changes there and in `crates/agent/src/wake.rs`, and people say their phrase again.
