// Lighthouse CI for the home page (Req 12.5). Run with `npm run lhci` from
// e2e/ or `make lighthouse` from the repo root; needs crates/site/dist/
// (`make build-site`). Lighthouse's default config is the mobile preset:
// formFactor "mobile", Moto G Power screen emulation, simulated slow-4G
// throttling. Reports go to e2e/.lighthouseci/ (gitignored).
//
// Server: e2e/server.mjs (CloudFront emulation over dist/) when present,
// otherwise LHCI's built-in static server over dist/. The home page needs no
// rewrites, so both give the same result for "/".
const fs = require("node:fs");
const path = require("node:path");

const PORT = Number(process.env.LHCI_PORT ?? 4180);
const DIST = path.resolve(__dirname, "../crates/site/dist");
const SERVER = path.join(__dirname, "server.mjs");
const useServer = fs.existsSync(SERVER) && !process.env.LHCI_STATIC;

const collect = {
  numberOfRuns: 3,
  settings: {
    // Headless Chrome; CHROME_PATH (env) selects a system Chrome if set.
    chromeFlags: "--headless=new --no-sandbox",
  },
};

if (process.env.LHCI_URL) {
  // Audit an already-running server or a deployed site.
  collect.url = [process.env.LHCI_URL];
} else if (useServer) {
  collect.startServerCommand = `node ${JSON.stringify(SERVER)}`;
  collect.startServerReadyPattern = String(PORT);
  collect.startServerReadyTimeout = 20000;
  collect.url = [`http://127.0.0.1:${PORT}/`];
  process.env.PORT = String(PORT);
} else {
  collect.staticDistDir = DIST;
  collect.url = ["/"];
}

module.exports = {
  ci: {
    collect,
    assert: {
      assertions: {
        "categories:performance": ["error", { minScore: 0.85, aggregationMethod: "median-run" }],
        "categories:accessibility": ["warn", { minScore: 0.9, aggregationMethod: "median-run" }],
        "categories:best-practices": ["warn", { minScore: 0.9, aggregationMethod: "median-run" }],
      },
    },
    upload: {
      target: "filesystem",
      outputDir: path.join(__dirname, ".lighthouseci"),
    },
  },
};
