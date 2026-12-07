// Country_Page Route_Map legend (Req 7.4): selecting a route emphasizes it
// and mutes the others; selecting it again restores all routes.
import { expect, test, waitForRouteMap } from "./support/page-health";

test("legend buttons toggle route emphasis", async ({ page }) => {
  await page.goto("/country/de");
  await waitForRouteMap(page);
  await expect(page.locator("#country-map-svg .map-selected").first()).toBeAttached();

  const ids = (await page.locator('[data-island="route-map"]').getAttribute("data-routes"))!.split(" ");
  expect(ids.length).toBeGreaterThan(1);
  const buttons = page.locator(".route-legend-btn");
  await expect(buttons).toHaveCount(ids.length);
  const line = (id: string) => page.locator(`#route-map-svg g[data-route="${id}"] .route-line`);

  for (let i = 0; i < ids.length; i++) {
    await expect(buttons.nth(i)).toHaveAttribute("aria-pressed", "false");
    await expect(line(ids[i])).not.toHaveClass(/route-(emphasized|muted)/);
  }

  await buttons.nth(1).click();
  await expect(buttons.nth(1)).toHaveAttribute("aria-pressed", "true");
  await expect(line(ids[1])).toHaveClass(/route-emphasized/);
  for (const [i, id] of ids.entries()) {
    if (i === 1) continue;
    await expect(buttons.nth(i)).toHaveAttribute("aria-pressed", "false");
    await expect(line(id)).toHaveClass(/route-muted/);
  }
  // The emphasized route is drawn on top.
  await expect(page.locator("#route-map-svg g[data-route]").last()).toHaveAttribute("data-route", ids[1]);

  // Selecting another route moves the emphasis.
  await buttons.nth(0).click();
  await expect(buttons.nth(0)).toHaveAttribute("aria-pressed", "true");
  await expect(buttons.nth(1)).toHaveAttribute("aria-pressed", "false");
  await expect(line(ids[0])).toHaveClass(/route-emphasized/);
  await expect(line(ids[1])).toHaveClass(/route-muted/);

  // Selecting it again shows all routes equally.
  await buttons.nth(0).click();
  for (const [i, id] of ids.entries()) {
    await expect(buttons.nth(i)).toHaveAttribute("aria-pressed", "false");
    await expect(line(id)).not.toHaveClass(/route-(emphasized|muted)/);
  }
});
