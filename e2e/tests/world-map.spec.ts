// World_Map interaction (Req 6.2, 6.3, 6.5): tooltips on hover and focus,
// arrow-key focus movement, Enter and click navigation.
import { expect, test, waitForWorldMap } from "./support/page-health";

const targets = "#world-map-svg .map-target";
const tooltip = "#world-map-svg .map-tooltip-text";

test.beforeEach(async ({ page }) => {
  await page.goto("/");
  await waitForWorldMap(page);
});

test("hovering a highlighted country shows its name and counts", async ({ page, isMobile }) => {
  test.skip(isMobile, "no hover on touch devices");
  // China: a large, compact shape, so the pointer at its box center is over it.
  const cn = page.locator(`${targets}[data-country="CN"]`);
  const label = (await cn.getAttribute("aria-label"))!;
  expect(label).toMatch(/^China: \d+ trains?, \d+ in development$/);
  await cn.hover();
  await expect(page.locator(tooltip)).toHaveText(label);
  await page.mouse.move(1, 1);
  await expect(page.locator(tooltip)).toHaveCount(0);
});

test("focusing a highlighted country shows its tooltip", async ({ page }) => {
  const first = page.locator(targets).first();
  await first.focus();
  await expect(page.locator(tooltip)).toHaveText((await first.getAttribute("aria-label"))!);
  await expect(page.locator(tooltip)).toContainText(/\d+ trains?, \d+ in development/);
});

test("arrow keys move focus between countries and wrap", async ({ page }) => {
  const count = await page.locator(targets).count();
  expect(count).toBeGreaterThan(2);
  const active = () => page.evaluate(() => document.activeElement?.id ?? "");

  await page.locator("#world-map-t-0").focus();
  await page.keyboard.press("ArrowRight");
  expect(await active()).toBe("world-map-t-1");
  await page.keyboard.press("ArrowDown");
  expect(await active()).toBe("world-map-t-2");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowLeft");
  expect(await active()).toBe("world-map-t-0");
  await page.keyboard.press("ArrowLeft");
  expect(await active()).toBe(`world-map-t-${count - 1}`);
  await page.keyboard.press("Home");
  expect(await active()).toBe("world-map-t-0");
  await page.keyboard.press("End");
  expect(await active()).toBe(`world-map-t-${count - 1}`);

  // The tooltip follows keyboard focus.
  const last = page.locator(`#world-map-t-${count - 1}`);
  await expect(page.locator(tooltip)).toHaveText((await last.getAttribute("aria-label"))!);
});

test("Enter opens the focused country", async ({ page }) => {
  await page.locator("#world-map-t-0").focus();
  await page.keyboard.press("ArrowRight");
  const code = await page.evaluate(() => (document.activeElement as HTMLElement).dataset.country!);
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(new RegExp(`/country/${code.toLowerCase()}$`));
  await expect(page.locator(`[data-island="country-map"][data-country="${code}"]`)).toBeAttached();
});

test("clicking a highlighted country opens its Country_Page", async ({ page }) => {
  await page.locator(`${targets}[data-country="DE"]`).click({ force: true });
  await expect(page).toHaveURL(/\/country\/de$/);
  await expect(page.locator("h1")).toContainText("Germany");
});
