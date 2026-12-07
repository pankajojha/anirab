import fs from "node:fs";
import { chromium, defineConfig, devices, webkit, type Project } from "@playwright/test";

// Serves the SSG output from crates/site/dist through server.mjs, which
// emulates CloudFront (index.html rewrite, 404 page, production CSP) and
// serves a fresh fixture /data/prices.json. Tests: tasks 16.1-16.2.
//
// Browsers: Playwright's bundled browsers are used when installed
// (`npx playwright install chromium webkit`). Without them, the Chromium
// projects fall back to the system Google Chrome (`channel: "chrome"`) and
// the WebKit project is skipped.

function installed(executablePath: () => string): boolean {
  try {
    return fs.existsSync(executablePath());
  } catch {
    return false;
  }
}

const hasBundledChromium = installed(() => chromium.executablePath());
const hasWebkit = installed(() => webkit.executablePath());
const chromeChannel = hasBundledChromium ? {} : { channel: "chrome" as const };

if (!hasWebkit && !process.env.E2E_WEBKIT_WARNED) {
  process.env.E2E_WEBKIT_WARNED = "1"; // inherited by workers: warn once
  console.warn("[playwright.config] WebKit is not installed; skipping the webkit project. Run `npx playwright install webkit`.");
}

const projects: Project[] = [
  { name: "chromium", use: { ...devices["Desktop Chrome"], ...chromeChannel } },
  ...(hasWebkit ? [{ name: "webkit", use: { ...devices["Desktop Safari"] } }] : []),
  // Pixel 7 descriptor: isMobile + hasTouch, Chromium engine.
  { name: "mobile", use: { ...devices["Pixel 7"], ...chromeChannel } },
];

const PORT = Number(process.env.E2E_PORT ?? 4173);

export default defineConfig({
  testDir: "./tests",
  use: { baseURL: process.env.BASE_URL ?? `http://localhost:${PORT}` },
  projects,
  webServer: process.env.BASE_URL
    ? undefined
    : {
        command: `node server.mjs --port ${PORT}`,
        url: `http://localhost:${PORT}/`,
        reuseExistingServer: !process.env.CI,
        timeout: 30_000,
      },
});
