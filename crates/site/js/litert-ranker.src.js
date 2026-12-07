// Optional on-device search re-ranker for /trains (task 8.13, Req 8.1).
//
// Bundled by esbuild (`npm run litert`) into `litert-build/ranker.js`, which
// `make build-site-litert` copies to `dist/assets/litert/ranker.js`. It is
// never part of the default build. The Rust TrainExplorer island injects it
// with `<script type="module" src>` (CSP `script-src 'self'`) only when the
// `litert` cargo feature is compiled in, the page opts in, and the user has
// typed a query. It is called through `globalThis.TrainAtlasLiteRt`.
//
// The deterministic Core_Crate `search` picks the matches. This module only
// returns an order: `rank(query, texts, timeoutMs)` resolves to a permutation
// of `0..texts.length` (most relevant first) or `null` on any failure or
// timeout, and the Rust side falls back to the deterministic order.
//
// Model contract (see crates/site/LITERT.md): a sentence-embedding `.tflite`
// with integer token inputs (`input_ids`, optionally `attention_mask` and
// `token_type_ids`, shape [1, L]) and one float output, either a pooled
// embedding [1, D] or token embeddings [1, L, D] (mean-pooled here), plus a
// BERT-style WordPiece `vocab.txt`. Everything is fetched from this origin.
import { loadAndCompile, loadLiteRt, Tensor } from "@litertjs/core";

const DEFAULTS = {
  wasmBase: "/assets/litert/wasm/",
  modelUrl: "/assets/litert/model/model.tflite",
  vocabUrl: "/assets/litert/model/vocab.txt",
  maxLen: 64,
  loadTimeoutMs: 30000,
};

let config = { ...DEFAULTS };
let ready = null; // Promise<{ model, vocab }>
const embeddings = new Map(); // text -> Float32Array (unit length)
const MAX_CACHED = 2048;

/** Overrides URLs or limits. Must be called before the first `rank`. */
function configure(json) {
  if (ready) return;
  try {
    const o = typeof json === "string" ? JSON.parse(json) : json || {};
    for (const k of Object.keys(DEFAULTS)) if (o[k] != null) config[k] = o[k];
  } catch {
    // keep defaults
  }
}

function withTimeout(promise, ms) {
  let t;
  const timeout = new Promise((_, reject) => {
    t = setTimeout(() => reject(new Error(`timed out after ${ms} ms`)), ms);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(t));
}

async function fetchOk(url) {
  const r = await fetch(url, { credentials: "same-origin" });
  if (!r.ok) throw new Error(`${url}: HTTP ${r.status}`);
  return r;
}

function load() {
  if (!ready) {
    ready = (async () => {
      const vocabText = await (await fetchOk(config.vocabUrl)).text();
      const vocab = parseVocab(vocabText);
      await loadLiteRt(config.wasmBase);
      const model = await loadAndCompile(config.modelUrl, { accelerator: "wasm" });
      return { model, vocab };
    })();
    // A failed load stays failed for this page; the Rust side stops asking.
  }
  return ready;
}

// ---------------------------------------------------------------------------
// WordPiece tokenizer (BERT uncased)
// ---------------------------------------------------------------------------

export function parseVocab(text) {
  const vocab = new Map();
  text.split(/\r?\n/).forEach((tok, i) => {
    if (tok.length > 0 && !vocab.has(tok)) vocab.set(tok, i);
  });
  return vocab;
}

const isPunct = (ch) => /[\p{P}\p{S}]/u.test(ch);
const isCjk = (ch) => /[\u4E00-\u9FFF\u3400-\u4DBF\uF900-\uFAFF\u3040-\u30FF\uAC00-\uD7AF]/u.test(ch);

function basicTokens(text) {
  const clean = text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const out = [];
  let cur = "";
  for (const ch of clean) {
    if (/\s/u.test(ch)) {
      if (cur) out.push(cur);
      cur = "";
    } else if (isPunct(ch) || isCjk(ch)) {
      if (cur) out.push(cur);
      out.push(ch);
      cur = "";
    } else {
      cur += ch;
    }
  }
  if (cur) out.push(cur);
  return out;
}

/** Token ids `[CLS] ... [SEP]`, truncated to `maxLen`. */
export function tokenize(text, vocab, maxLen) {
  const unk = vocab.get("[UNK]") ?? 100;
  const ids = [vocab.get("[CLS]") ?? 101];
  for (const word of basicTokens(text)) {
    const chars = [...word];
    if (chars.length > 100) {
      ids.push(unk);
      continue;
    }
    const pieces = [];
    let start = 0;
    let bad = false;
    while (start < chars.length) {
      let end = chars.length;
      let found = null;
      while (start < end) {
        const sub = (start > 0 ? "##" : "") + chars.slice(start, end).join("");
        if (vocab.has(sub)) {
          found = vocab.get(sub);
          break;
        }
        end -= 1;
      }
      if (found === null) {
        bad = true;
        break;
      }
      pieces.push(found);
      start = end;
    }
    if (bad) ids.push(unk);
    else ids.push(...pieces);
  }
  ids.length = Math.min(ids.length, maxLen - 1);
  ids.push(vocab.get("[SEP]") ?? 102);
  return ids;
}

// ---------------------------------------------------------------------------
// Embedding and ranking
// ---------------------------------------------------------------------------

function intArray(dtype, values) {
  return dtype === "int64" ? BigInt64Array.from(values, (v) => BigInt(v)) : Int32Array.from(values);
}

async function embed(state, text) {
  const hit = embeddings.get(text);
  if (hit) return hit;
  const { model, vocab } = state;
  const inputs = model.getInputDetails();
  const fixed = inputs[0] && inputs[0].shape.length > 1 && inputs[0].shape[1] > 0 ? inputs[0].shape[1] : 0;
  const maxLen = fixed || config.maxLen;
  const ids = tokenize(text, vocab, maxLen);
  const len = fixed || ids.length;
  const padded = new Array(len).fill(0);
  const mask = new Array(len).fill(0);
  ids.forEach((id, i) => {
    padded[i] = id;
    mask[i] = 1;
  });
  const feeds = {};
  const tensors = [];
  for (const d of inputs) {
    const n = d.name.toLowerCase();
    const values = n.includes("mask") ? mask : n.includes("type") || n.includes("segment") ? new Array(len).fill(0) : padded;
    const t = new Tensor(intArray(d.dtype, values), [1, len], d.dtype);
    tensors.push(t);
    feeds[d.name] = t;
  }
  let outputs;
  try {
    outputs = await model.run(feeds);
  } finally {
    tensors.forEach((t) => t.delete());
  }
  const out = Object.values(outputs)[0];
  const host = await out.moveTo("wasm");
  const data = Float32Array.from(host.toTypedArray());
  const shape = Array.from(host.shape ?? out.shape ?? []);
  host.delete();
  Object.values(outputs).forEach((t) => t.delete && !t.deleted && t.delete());

  let vec;
  if (shape.length === 3) {
    const [, l, dim] = shape;
    vec = new Float32Array(dim);
    let count = 0;
    for (let i = 0; i < l; i += 1) {
      if (!mask[i]) continue;
      count += 1;
      for (let j = 0; j < dim; j += 1) vec[j] += data[i * dim + j];
    }
    for (let j = 0; j < dim; j += 1) vec[j] /= Math.max(count, 1);
  } else {
    vec = data;
  }
  let norm = 0;
  for (const v of vec) norm += v * v;
  norm = Math.sqrt(norm) || 1;
  const unit = vec.map((v) => v / norm);
  if (embeddings.size >= MAX_CACHED) embeddings.clear();
  embeddings.set(text, unit);
  return unit;
}

function dot(a, b) {
  let s = 0;
  for (let i = 0; i < Math.min(a.length, b.length); i += 1) s += a[i] * b[i];
  return s;
}

/** Stable order by descending score: ties keep the deterministic order. */
export function orderByScore(scores) {
  return scores
    .map((s, i) => [Number.isFinite(s) ? s : -Infinity, i])
    .sort((a, b) => b[0] - a[0] || a[1] - b[1])
    .map(([, i]) => i);
}

async function rankInner(query, texts) {
  const state = await withTimeout(load(), config.loadTimeoutMs);
  const q = await embed(state, query);
  const scores = [];
  for (const t of texts) scores.push(dot(q, await embed(state, t)));
  return orderByScore(scores);
}

/** Resolves to a permutation of `0..texts.length`, or `null` on failure. */
async function rank(query, texts, timeoutMs) {
  try {
    const list = Array.from(texts ?? [], String);
    if (list.length < 2) return list.map((_, i) => i);
    return await withTimeout(rankInner(String(query), list), Number(timeoutMs) || 3000);
  } catch (e) {
    console.warn("LiteRT ranker:", e && e.message ? e.message : e);
    return null;
  }
}

globalThis.TrainAtlasLiteRt = { configure, rank };
