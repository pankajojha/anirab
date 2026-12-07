// Shared fixture for the task 16.1 end-to-end specs: every test page is
// watched for console errors, uncaught exceptions, and CSP violations
// (`securitypolicyviolation` events), and the test fails if any occurred.
import { test as base, expect, type Page } from "@playwright/test";

type Health = {
  /** Console errors and page errors seen so far. */
  errors: string[];
  /** CSP violations reported by the page. */
  csp: string[];
  /** Console errors matching these patterns are not reported (e.g. the expected 404). */
  allow: RegExp[];
};

export const test = base.extend<{ health: Health }>({
  health: [
    async ({ page }, use) => {
      const health: Health = { errors: [], csp: [], allow: [] };
      await page.exposeFunction("__e2eReportCsp", (v: string) => health.csp.push(v));
      // Runs before any page script; init scripts are not subject to the page CSP.
      await page.addInitScript(() => {
        document.addEventListener("securitypolicyviolation", (e) => {
          const report = (window as unknown as { __e2eReportCsp?: (v: string) => void }).__e2eReportCsp;
          report?.(`${e.violatedDirective} blocked ${e.blockedURI || "inline"} at ${location.pathname}`);
        });
      });
      page.on("console", (m) => {
        if (m.type() === "error") health.errors.push(`console: ${m.text()} (${m.location().url})`);
      });
      page.on("pageerror", (e) => health.errors.push(`pageerror: ${e.message}`));
      await use(health);
      const errors = health.errors.filter((e) => !health.allow.some((re) => re.test(e)));
      expect(health.csp, "CSP violations").toEqual([]);
      expect(errors, "console errors").toEqual([]);
    },
    { auto: true },
  ],
});

export { expect };

/** Waits for the World_Map island to render its country targets. */
export async function waitForWorldMap(page: Page) {
  await expect(page.locator("#world-map-svg .map-target").first()).toBeAttached({ timeout: 20_000 });
}

/** Waits for the RouteMap island to render its legend. */
export async function waitForRouteMap(page: Page) {
  await expect(page.locator(".route-legend-btn").first()).toBeVisible({ timeout: 20_000 });
}

/** Waits for the /trains explorer island to mount. */
export async function waitForExplorer(page: Page) {
  await expect(page.locator("#train-search")).toBeVisible({ timeout: 20_000 });
}

/** Parses a d3-zoom `translate(x,y) scale(k)` transform attribute. */
export function zoomOf(transform: string | null): { k: number; x: number; y: number } {
  if (!transform) return { k: 1, x: 0, y: 0 };
  const t = /translate\(\s*([-\d.e]+)[ ,]+([-\d.e]+)\s*\)/.exec(transform);
  const s = /scale\(\s*([-\d.e]+)\s*\)/.exec(transform);
  return { k: s ? Number(s[1]) : 1, x: t ? Number(t[1]) : 0, y: t ? Number(t[2]) : 0 };
}
