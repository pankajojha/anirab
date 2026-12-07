# Optional LiteRT.js search re-ranking on `/trains`

This feature (task 8.13, Req 8.1) reorders text-search matches on the
TrainExplorer by semantic similarity computed in the browser with
[LiteRT.js](https://ai.google.dev/edge/litert/web) (`@litertjs/core`, Apache-2.0).
It is off by default.

## What it may and may not do

- The Core_Crate's deterministic `search` always decides the match set.
- The ranker only returns an order. `ranked_search` (`src/pages/trains.rs`) and
  `apply_order` (`src/litert.rs`) use that order only if it is an exact
  permutation of the matches.
- Until an order arrives, and whenever ranking fails, times out (3 s per query,
  30 s for the first runtime and model load), or returns an invalid order, the
  deterministic order is shown. After two consecutive failures (for example, a
  missing model), the ranker stops sending requests for the rest of the page view.
- Filters and an explicit sort key still apply on top of the reranked order.

## Gates

All of these must be true before anything LiteRT-related is downloaded:

1. **Build:** the `litert` cargo feature (`make build-site-litert`). Without it,
   `make build-site` output contains no LiteRT files and no reference to them.
   The HTML, `boot.js`, and the WASM client have none.
2. **Page opt-in:** `data-ranker="litert"` on the TrainExplorer mount (the
   prerender emits it when built with `--features ssr,litert`), or
   `?ranker=litert` in the URL.
3. **A typed query:** `/assets/litert/ranker.js`, the runtime WASM, the model,
   and the vocabulary are fetched on the first ranking request. That request
   needs a non-empty query with two or more matches. Nothing loads on the home
   page or on page load.

Everything is served from this origin. The CSP stays `script-src 'self'
'wasm-unsafe-eval'; connect-src 'self'`. LiteRT.js loads its runtime with a
same-origin `<script src>` and instantiates WASM, which `'wasm-unsafe-eval'`
allows. Only the plain and compat runtime variants are shipped. The threaded
variant needs cross-origin isolation, and JSPI is opt-in; neither is requested.

## Pieces

| File | Role |
|---|---|
| `js/litert-ranker.src.js` | ES module exposing `globalThis.TrainAtlasLiteRt.{configure, rank}`. It loads the runtime and model lazily, runs a BERT WordPiece tokenizer, embeds the query and candidates (cached per text), and ranks by cosine similarity with a stable tie order. `rank` resolves to `null` on any error or timeout. |
| `scripts/build-litert.mjs` (`npm run litert`) | Bundles the module with esbuild into `litert-build/ranker.js` (~50 kB), copies the runtime WASM (~22 MB for both variants), copies `litert-model/` if present, and writes `LICENSE.md`. |
| `src/litert.rs` | Flag parsing, `LiteRtConfig`, `apply_order`, `CachedRanker` (a synchronous `SearchRanker` over an async `RankBackend`), and the wasm-bindgen bridge (`litert` feature + wasm32 only). |
| `src/pages/trains.rs` | Installs the ranker on island mount and re-renders when an order arrives. It also keeps `ranker=litert` in the URL during `replaceState`. |
| `src/bin/prerender.rs --litert <dir>` | Copies `litert-build/` to `dist/assets/litert/`. |

## Adding a model

No model is committed. The repository does not vendor large binaries, and
the model choice depends on your size budget and license. Without a model,
the build prints a warning and the ranker fails closed to the deterministic order.

Put these files in `crates/site/litert-model/` (gitignored):

- `model.tflite`: a sentence-embedding model with **integer token inputs**.
  LiteRT.js tensors are numeric only, so models with string inputs or
  SentencePiece custom ops (for example, MediaPipe's Universal Sentence
  Encoder) do not work. Inputs are matched by name: a name containing `mask`
  gets the attention mask, a name containing `type` or `segment` gets zeros,
  and anything else gets token ids. All inputs have shape `[1, L]`, int32 or
  int64. Fixed `L` is read from the model; otherwise up to 64 tokens are used.
  The output is the first tensor, either a pooled `[1, D]` embedding or
  `[1, L, D]` token embeddings, which are mean-pooled over the mask.
- `vocab.txt`: the BERT-style WordPiece vocabulary that matches the model
  (uncased, one token per line, with `[CLS]`, `[SEP]`, `[UNK]`).
- `LICENSE` (or similar): the model's license. It is copied next to the model.

A suitable candidate is a MiniLM-class sentence encoder (for example,
`sentence-transformers/all-MiniLM-L6-v2`, Apache-2.0), converted to `.tflite`
with int8 dynamic-range quantization (roughly 20–25 MB) using
[`ai-edge-torch`](https://github.com/google-ai-edge/ai-edge-torch) or the
LiteRT converter. Check the model in the
[LiteRT.js model tester](https://www.npmjs.com/package/@litertjs/model-tester)
before shipping it. Smaller distilled encoders cut download size further.

To serve the files from other same-origin paths, set `data-ranker-model`,
`data-ranker-vocab`, or `data-ranker-wasm` on the TrainExplorer mount. Only
paths starting with a single `/` are accepted.

## Build and verify

```sh
make build-site-litert          # site + ranker assets in crates/site/dist/assets/litert/
# open /trains?ranker=litert (or any /trains page in this build) and type a query
make build-site                 # default build: no LiteRT files or references
```

## Performance (Req 12.5)

The home page is unaffected because nothing loads there. On `/trains`, the
runtime and model load in the background after the first query, and results
render with the deterministic order immediately. The hashed-asset caching rule
does not apply to `assets/litert/` files (their names are not hashed). If you
ship this, give them a long cache lifetime by versioning the directory.
