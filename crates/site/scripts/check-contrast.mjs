// Checks the theme tokens in tailwind.css against WCAG 2.2 contrast minimums.
//   node scripts/check-contrast.mjs          verify (exit 1 on a failing pair)
//   node scripts/check-contrast.mjs --write  also refresh the ratio table in the
//                                            tailwind.css comment block
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const css = path.join(path.dirname(fileURLToPath(import.meta.url)), "../tailwind.css");
const src = fs.readFileSync(css, "utf8");
const THEMES = ["purple", "midnight", "light", "teal", "sunset"];

function tokens(theme) {
  const blocks = [...src.matchAll(/([^{}]*)\{([^{}]*)\}/g)];
  const out = {};
  for (const [, sel, body] of blocks) {
    const hit = theme === "purple" ? /:root|data-theme="purple"/.test(sel) : sel.includes(`data-theme="${theme}"`);
    if (!hit) continue;
    for (const [, k, v] of body.matchAll(/--([\w-]+):\s*(#[0-9a-fA-F]{6})\s*;/g)) out[k] = v;
  }
  return out;
}
const lum = (hex) => {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const [r, g, b] = c.map((x) => (x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a, b) => {
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

// [label as written in the comment block, foreground token, background token, minimum]
const PAIRS = [
  ["foreground / background", "foreground", "background", 4.5],
  ["card-foreground / card", "card-foreground", "card", 4.5],
  ["muted-foreground / background", "muted-foreground", "background", 4.5],
  ["muted-foreground / card", "muted-foreground", "card", 4.5],
  ["muted-foreground / muted", "muted-foreground", "muted", 4.5],
  ["card-foreground / muted", "card-foreground", "muted", 4.5],
  ["secondary-foreground / secondary", "secondary-foreground", "secondary", 4.5],
  ["accent-foreground / accent", "accent-foreground", "accent", 4.5],
  ["primary-foreground / primary", "primary-foreground", "primary", 4.5],
  ["link / background", "link", "background", 4.5],
  ["link / card", "link", "card", 4.5],
  ["header-foreground / header", "header-foreground", "header", 4.5],
  ["header-foreground / header-hover", "header-foreground", "header-hover", 4.5],
  ["header-foreground / header-current", "header-foreground", "header-current", 4.5],
  ["hero-foreground / hero-from", "hero-foreground", "hero-from", 4.5],
  ["hero-foreground / hero-to", "hero-foreground", "hero-to", 4.5],
  ["ring / background (UI)", "ring", "background", 3],
  ["ring / card (UI)", "ring", "card", 3],
  ["header-ring / header (UI)", "header-ring", "header", 3],
  ["input / background (UI)", "input", "background", 3],
  ["input / card (UI)", "input", "card", 3],
  ["logo-heart / header (UI)", "logo-heart", "header", 3],
];

let failed = 0;
const rows = PAIRS.map(([label, fg, bg, min]) => {
  const cells = THEMES.map((t) => {
    const tk = tokens(t);
    if (!tk[fg] || !tk[bg]) {
      failed++;
      console.error(`${t}: missing --${fg} or --${bg}`);
      return "?";
    }
    const r = ratio(tk[fg], tk[bg]);
    if (r < min) {
      failed++;
      console.error(`FAIL ${t}: ${label} = ${r.toFixed(2)} (< ${min})`);
    }
    return r.toFixed(1);
  });
  return [label, cells];
});

if (process.argv.includes("--write")) {
  let out = src;
  for (const [label, cells] of rows) {
    const re = new RegExp(`^(   ${label.replace(/[()/]/g, "\\$&")}) *.*$`, "m");
    out = out.replace(re, (_, head) => head.padEnd(36) + cells.map((c) => c.padEnd(8)).join("").trimEnd());
  }
  fs.writeFileSync(css, out);
}
for (const [label, cells] of rows) console.log(label.padEnd(36), cells.join("  "));
process.exit(failed ? 1 : 0);
