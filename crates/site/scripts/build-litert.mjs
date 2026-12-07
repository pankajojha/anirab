// Assembles the optional LiteRT.js ranker assets into `litert-build/`
// (task 8.13). Only `make build-site-litert` runs this; the default build
// never does, so `dist/` has no LiteRT files unless the feature is on.
//
// Output (copied by `prerender --litert litert-build` to dist/assets/litert/):
//   ranker.js            esbuild bundle of js/litert-ranker.src.js + @litertjs/core
//   wasm/                LiteRT.js runtime: the plain and compat variants only
//                        (threaded needs cross-origin isolation, JSPI is opt-in)
//   model/               copied from litert-model/ (model.tflite, vocab.txt, LICENSE)
//                        if present; see LITERT.md
import { build } from "esbuild";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const out = join(root, "litert-build");
const wasmSrc = join(root, "node_modules/@litertjs/core/wasm");
const modelSrc = join(root, "litert-model");
const WASM_FILES = [
  "litert_wasm_internal.js",
  "litert_wasm_internal.wasm",
  "litert_wasm_compat_internal.js",
  "litert_wasm_compat_internal.wasm",
];

const mb = (p) => (statSync(p).size / 1e3).toFixed(0) + " kB";

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, "wasm"), { recursive: true });

await build({
  entryPoints: [join(root, "js/litert-ranker.src.js")],
  bundle: true,
  format: "esm",
  minify: true,
  target: "es2020",
  outfile: join(out, "ranker.js"),
  logLevel: "warning",
});
console.log(`litert: ranker.js ${mb(join(out, "ranker.js"))}`);

for (const f of WASM_FILES) {
  const src = join(wasmSrc, f);
  if (!existsSync(src)) throw new Error(`${src} missing; run npm ci in crates/site`);
  copyFileSync(src, join(out, "wasm", f));
  console.log(`litert: wasm/${f} ${mb(src)}`);
}

const version = JSON.parse(readFileSync(join(root, "node_modules/@litertjs/core/package.json"), "utf8")).version;
writeFileSync(
  join(out, "LICENSE.md"),
  `# LiteRT.js ranker assets\n\n` +
    `- \`ranker.js\` bundles [@litertjs/core](https://www.npmjs.com/package/@litertjs/core) ${version} and ` +
    `@litertjs/wasm-utils (Apache-2.0, Copyright 2025 Google LLC, https://www.apache.org/licenses/LICENSE-2.0).\n` +
    `- \`wasm/\` is copied unmodified from @litertjs/core ${version} (Apache-2.0, Copyright 2025 Google LLC).\n` +
    `- \`model/\`, if present, carries its own license file; see crates/site/LITERT.md.\n`,
);

const required = ["model.tflite", "vocab.txt"];
if (required.every((f) => existsSync(join(modelSrc, f)))) {
  mkdirSync(join(out, "model"), { recursive: true });
  for (const f of readdirSync(modelSrc)) {
    if (f.startsWith(".")) continue;
    copyFileSync(join(modelSrc, f), join(out, "model", f));
    console.log(`litert: model/${f} ${mb(join(modelSrc, f))}`);
  }
} else {
  console.warn(
    "litert: no model in crates/site/litert-model/ (model.tflite + vocab.txt); " +
      "the ranker will fail to load and /trains keeps the deterministic order. See LITERT.md.",
  );
}
