// Builds dist/index.html: one self-contained file with the bundled JS and
// CSS inlined, as MCP Apps hosts load it into a srcdoc/sandboxed iframe with
// no base URL (no external <script src> or <link href> can resolve).
import { build } from "esbuild";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const src = (p) => join(root, "src", p);

const [js, css] = await Promise.all([
  build({
    entryPoints: [src("main.ts")],
    bundle: true,
    minify: true,
    format: "iife",
    target: ["es2020"],
    legalComments: "none",
    write: false,
  }).then((r) => r.outputFiles[0].text),
  build({ entryPoints: [src("styles.css")], bundle: true, minify: true, write: false }).then((r) => r.outputFiles[0].text),
]);

// Keep inline content from terminating its own element.
const safeJs = js.replace(/<\/(script)/gi, "<\\/$1");
const safeCss = css.replace(/<\/(style)/gi, "<\\/$1");

const template = await readFile(src("index.html"), "utf8");
const html = template
  .replace("<!--STYLES-->", () => `<style>${safeCss}</style>`)
  .replace("<!--SCRIPT-->", () => `<script>${safeJs}</script>`);

if (/<script[^>]+src=|<link[^>]+href=|https?:\/\/[^"'\s]*\.(js|css)\b/i.test(html)) {
  throw new Error("dist/index.html must not reference external scripts or styles");
}

await mkdir(join(root, "dist"), { recursive: true });
await writeFile(join(root, "dist", "index.html"), html);
console.log(`dist/index.html ${html.length} bytes (${(Buffer.byteLength(html) / 1024).toFixed(1)} KiB)`);
