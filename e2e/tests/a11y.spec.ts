// Accessibility checks (task 16.2, Req 12.3, 12.6).
//
// Every page type is scanned with axe for WCAG 2.0/2.1/2.2 A and AA after the
// WASM islands have mounted and prices have loaded. Prices come from a
// deterministic fixture built from data/curated-prices.json with fresh
// timestamps, one "available" record, and one price-drop Deal, so the Deal and
// availability badges are on the page while axe runs.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";

const WCAG_TAGS = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"];

const PAGES: { name: string; path: string; status?: number }[] = [
  { name: "home", path: "/" },
  { name: "trains", path: "/trains" },
  { name: "country jp", path: "/country/jp" },
  { name: "country fr", path: "/country/fr" },
  { name: "train n700s", path: "/train/n700s" },
  { name: "train eurostar", path: "/train/eurostar" },
  { name: "in development", path: "/in-development" },
  { name: "deals", path: "/deals" },
  { name: "not found", path: "/no-such-page-16-2", status: 404 },
];

/** The deal record in the fixture (`n700s-tokaido|green`). */
const DEAL_KEY = { route_id: "n700s-tokaido", service_class_id: "green" };
/** The record shown as "Available" in the fixture (`n700s-tokaido|ordinary`). */
const AVAILABLE_KEY = { route_id: "n700s-tokaido", service_class_id: "ordinary" };

type Curated = {
  route_id: string;
  service_class_id: string;
  currency: string;
  min: number;
  max?: number;
};

function pricesFixture(): string {
  // testDir is e2e/tests; the curated data file lives at the repo root.
  const file = resolve(test.info().project.testDir, "../../data/curated-prices.json");
  const curated: Curated[] = JSON.parse(readFileSync(file, "utf8"));
  const now = new Date().toISOString();
  const same = (r: Curated, k: typeof DEAL_KEY) =>
    r.route_id === k.route_id && r.service_class_id === k.service_class_id;
  const records = curated.map((r) => {
    const base = {
      route_id: r.route_id,
      service_class_id: r.service_class_id,
      currency: r.currency,
      min: r.min,
      ...(r.max !== undefined ? { max: r.max } : {}),
      availability: same(r, AVAILABLE_KEY) ? "available" : "limited",
      promotion: false,
      provider_id: "curated",
      retrieved_at: now,
    };
    return same(r, DEAL_KEY)
      ? { ...base, is_deal: true, deal_reason: "price_drop", savings_pct: 25, median_min_30d: r.min / 0.75 }
      : { ...base, is_deal: false };
  });
  return JSON.stringify({ schema_version: 1, generated_at: now, deal_threshold_pct: 15, records });
}

let prices: string | undefined;

/** Serves the price fixture, opens `path`, and waits for islands and prices. */
async function open(page: Page, path: string) {
  await page.route("**/data/prices.json", (route) =>
    route.fulfill({ status: 200, contentType: "application/json", body: (prices ??= pricesFixture()) }),
  );
  const response = await page.goto(path);
  await page.waitForLoadState("networkidle");
  // Islands remove their pre-rendered fallback children when they mount.
  await expect(page.locator("[data-island] > [data-island-fallback]")).toHaveCount(0);
  await expect(page.getByText("Loading price…")).toHaveCount(0);
  return response;
}

test.describe("WCAG 2.2 AA (axe)", () => {
  for (const p of PAGES) {
    test(`${p.name} (${p.path}) has no axe violations`, async ({ page }) => {
      const response = await open(page, p.path);
      expect(response?.status()).toBe(p.status ?? 200);
      const results = await new AxeBuilder({ page }).withTags(WCAG_TAGS).analyze();
      const summary = results.violations.map((v) => ({
        id: v.id,
        impact: v.impact,
        help: v.help,
        targets: v.nodes.slice(0, 5).map((n) => n.target.join(" ")),
      }));
      expect(summary, JSON.stringify(summary, null, 2)).toEqual([]);
    });
  }
});

test.describe("status is conveyed with text (Req 12.6)", () => {
  test("train page labels Deal and availability in text", async ({ page }) => {
    await open(page, "/train/n700s");
    const main = page.locator("main");
    await expect(main.getByText(/^Deal\b/).first()).toBeVisible();
    await expect(main.getByText("Available", { exact: true }).first()).toBeVisible();
    await expect(main.getByText("Limited availability").first()).toBeVisible();
  });

  test("deals page lists the Deal with a text badge and savings", async ({ page }) => {
    await open(page, "/deals");
    await expect(page.locator("main").getByText(/Deal\s*[−-]\s*25%/).first()).toBeVisible();
  });

  test("missing prices read 'Availability unknown'", async ({ page }) => {
    await page.route("**/data/prices.json", (route) => route.fulfill({ status: 404, body: "" }));
    await page.goto("/train/n700s");
    await page.waitForLoadState("networkidle");
    const main = page.locator("main");
    await expect(main.getByText("Price not available").first()).toBeVisible();
    await expect(main.getByText("Availability unknown").first()).toBeVisible();
  });
});

test("highlighted countries on the World_Map are reachable by keyboard", async ({ page }) => {
  await open(page, "/");
  const targets = page.locator('[data-island] .map-target[tabindex="0"][role="link"]');
  expect(await targets.count()).toBeGreaterThan(0);
  const first = targets.first();
  await first.focus();
  await expect(first).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(targets.nth(1)).toBeFocused();
  await expect(first).toHaveAttribute("aria-label", /\S/);
});
