// /trains search, filters, and sort (Req 8.4, 8.5): every change updates
// the query string, a reload restores the view from it, and "Clear all
// filters" resets both the view and the URL.
import type { Page } from "@playwright/test";
import { expect, test, waitForExplorer } from "./support/page-health";

const status = (page: Page) => page.locator('[role="status"][aria-live="polite"]');
const cardTitles = (page: Page) => page.locator('section[aria-labelledby="results-heading"] h3 a');

/** The filter panel starts collapsed below 768 px; open it before using a filter. */
async function openFilters(page: Page) {
  const panel = page.locator("details.filters");
  if (!(await panel.evaluate((d: HTMLDetailsElement) => d.open))) await panel.locator("summary").click();
}
function query(page: Page): URLSearchParams {
  return new URL(page.url()).searchParams;
}

test("filter and sort changes update the URL and survive a reload", async ({ page }) => {
  await page.goto("/trains");
  await waitForExplorer(page);
  await openFilters(page);
  await expect(page).toHaveURL(/\/trains$/);
  const all = await cardTitles(page).count();
  expect(all).toBeGreaterThan(3);

  await page.locator("#filter-type-high_speed").check();
  await expect.poll(() => query(page).get("type")).toBe("high_speed");

  await page.locator("#filter-min-speed").selectOption("300");
  await expect.poll(() => query(page).get("min_speed_kmh")).toBe("300");

  await page.locator("#sort-key").selectOption("speed");
  await page.locator("#sort-dir").selectOption("desc");
  await expect.poll(() => query(page).get("dir")).toBe("desc");
  expect(query(page).get("sort")).toBe("speed");

  const filtered = await cardTitles(page).allTextContents();
  expect(filtered.length).toBeGreaterThan(0);
  expect(filtered.length).toBeLessThan(all);
  const url = page.url();
  const summary = await status(page).textContent();

  await page.reload();
  await waitForExplorer(page);
  await openFilters(page);
  expect(page.url()).toBe(url);
  await expect(page.locator("#filter-type-high_speed")).toBeChecked();
  await expect(page.locator("#filter-min-speed")).toHaveValue("300");
  await expect(page.locator("#sort-key")).toHaveValue("speed");
  await expect(page.locator("#sort-dir")).toHaveValue("desc");
  await expect(status(page)).toHaveText(summary!);
  await expect(cardTitles(page)).toHaveText(filtered);
});

test("a shared URL opens the filtered view", async ({ page }) => {
  await page.goto("/trains?q=shinkansen&country=jp");
  await waitForExplorer(page);
  await openFilters(page);
  await expect(page.locator("#train-search")).toHaveValue("shinkansen");
  await expect(page.locator("#filter-country-jp")).toBeChecked();
  const titles = await cardTitles(page).allTextContents();
  expect(titles.length).toBeGreaterThan(0);
});

test("search text updates the URL; no matches offers Clear all filters", async ({ page }) => {
  await page.goto("/trains");
  await waitForExplorer(page);
  await openFilters(page);
  const all = await cardTitles(page).count();

  await page.locator("#filter-country-de").check();
  await page.locator("#train-search").fill("zzzz-no-such-train");
  await expect.poll(() => query(page).get("q")).toBe("zzzz-no-such-train");
  expect(query(page).get("country")?.toLowerCase()).toBe("de");
  await expect(page.getByText("No trains match")).toBeVisible();
  await expect(cardTitles(page)).toHaveCount(0);

  // Both the toolbar and the empty state have the control; use the empty state's.
  const results = page.locator('section[aria-labelledby="results-heading"]');
  await results.getByRole("button", { name: "Clear all filters" }).click();
  await expect(page).toHaveURL(/\/trains$/);
  await expect(page.locator("#train-search")).toHaveValue("");
  await expect(page.locator("#filter-country-de")).not.toBeChecked();
  await expect(cardTitles(page)).toHaveCount(all);
});
