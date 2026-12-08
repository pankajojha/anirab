// Responsive layout checks (task 16.2, Req 12.1, 12.2).
//
// Each page type is opened at 320, 768, 1280 and 2560 px wide and must not
// scroll horizontally once the WASM islands have mounted. Below 768 px card
// grids are a single column. The navigation sits behind a "Menu" button below
// 1200 px (the header also holds the theme switcher) and is shown in full from
// 1200 px.
import { expect, test, type Page } from "@playwright/test";

const WIDTHS = [320, 768, 1280, 2560] as const;
const HEIGHT = 900;
/** Tailwind `lg`: the full navigation replaces the Menu button. */
const NAV_BREAKPOINT = 1200;

const PAGES = [
  "/",
  "/trains",
  "/country/jp",
  "/country/fr",
  "/train/n700s",
  "/train/eurostar",
  "/in-development",
  "/deals",
  "/no-such-page-16-2",
];

/** Card grids rendered by `ResponsiveGrid` (grid-cols-1 md:grid-cols-2). */
const CARD_GRID = "main .grid.grid-cols-1.md\\:grid-cols-2";

async function open(page: Page, path: string) {
  await page.goto(path);
  await page.waitForLoadState("networkidle");
  // Islands remove their pre-rendered fallback children when they mount.
  await expect(page.locator("[data-island] > [data-island-fallback]")).toHaveCount(0);
}

async function horizontalOverflow(page: Page) {
  return page.evaluate(() => ({
    scrollWidth: document.documentElement.scrollWidth,
    innerWidth: window.innerWidth,
  }));
}

for (const width of WIDTHS) {
  test.describe(`${width} px viewport`, () => {
    test.use({ viewport: { width, height: HEIGHT } });

    for (const path of PAGES) {
      test(`${path} has no horizontal scroll`, async ({ page }) => {
        await open(page, path);
        const { scrollWidth, innerWidth } = await horizontalOverflow(page);
        expect(scrollWidth, `scrollWidth ${scrollWidth} > innerWidth ${innerWidth}`).toBeLessThanOrEqual(innerWidth);
      });
    }

    test("navigation matches the breakpoint", async ({ page }) => {
      await open(page, "/");
      const menu = page.locator("header summary", { hasText: "Menu" });
      const desktopNav = page.locator('header nav[aria-label="Main"]').first();
      if (width < NAV_BREAKPOINT) {
        await expect(menu).toBeVisible();
        await expect(desktopNav).toBeHidden();
        const mobileNav = page.locator('header details[data-nav-menu] nav[aria-label="Main"]');
        await expect(mobileNav).toBeHidden();
        await menu.click();
        await expect(mobileNav).toBeVisible();
        await expect(mobileNav.getByRole("link", { name: "Trains" })).toBeVisible();
        await expect(mobileNav.getByRole("link", { name: "Deals" })).toBeVisible();
        await expect(mobileNav.getByRole("link", { name: "India timetable" })).toBeVisible();
        await expect(page.getByRole("radio", { name: "Midnight" })).toBeVisible();
      } else {
        await expect(menu).toBeHidden();
        await expect(desktopNav).toBeVisible();
        await expect(desktopNav.getByRole("link", { name: "In development" })).toBeVisible();
        await expect(desktopNav.getByRole("link", { name: "India timetable" })).toBeVisible();
      }
    });

    test("card grid columns match the breakpoint", async ({ page }) => {
      for (const path of ["/", "/trains"]) {
        await open(page, path);
        const cards = page.locator(`${CARD_GRID} > *`);
        expect(await cards.count(), `${path} card count`).toBeGreaterThan(1);
        const a = await cards.nth(0).boundingBox();
        const b = await cards.nth(1).boundingBox();
        expect(a && b, `${path} card boxes`).toBeTruthy();
        if (width < 768) {
          expect(b!.x, `${path} second card x`).toBeCloseTo(a!.x, 0);
          expect(b!.y, `${path} second card below first`).toBeGreaterThan(a!.y + a!.height - 1);
        } else {
          expect(b!.x, `${path} second card beside first`).toBeGreaterThan(a!.x + a!.width - 1);
        }
      }
    });
  });
}
