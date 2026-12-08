// Theme switcher: purple by default, choice persists in localStorage and is
// applied by /assets/theme.js before first paint; without JavaScript the
// purple theme shows and the switcher is hidden.
import { expect, test } from "@playwright/test";

async function pick(page: import("@playwright/test").Page, name: string) {
  // Below 1200 px the switcher lives inside the Menu panel.
  const radio = page.getByRole("radio", { name });
  if (!(await radio.isVisible())) await page.locator("header summary", { hasText: "Menu" }).click();
  await radio.check();
}

test("purple is the default and the choice persists across pages and reloads", async ({ page }) => {
  await page.goto("/");
  const theme = () => page.evaluate(() => document.documentElement.dataset.theme);
  expect(await theme()).toBe("purple");
  await expect(page.locator("html")).toHaveClass(/\bjs\b/);
  const purpleBg = await page.evaluate(() => getComputedStyle(document.body).backgroundColor);

  await pick(page, "Midnight");
  expect(await theme()).toBe("midnight");
  expect(await page.evaluate(() => localStorage.getItem("theme"))).toBe("midnight");
  expect(await page.evaluate(() => getComputedStyle(document.body).backgroundColor)).not.toBe(purpleBg);

  await page.goto("/trains");
  expect(await theme()).toBe("midnight");
  await page.reload();
  expect(await theme()).toBe("midnight");
  await pick(page, "Midnight");
  await expect(page.getByRole("radio", { name: "Midnight" })).toBeChecked();

  for (const name of ["Light", "Teal", "Sunset", "Purple"]) {
    await pick(page, name);
    expect(await theme()).toBe(name.toLowerCase());
  }
});

test("an unknown stored theme falls back to purple", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("theme", "<script>"));
  await page.goto("/");
  expect(await page.evaluate(() => document.documentElement.dataset.theme)).toBe("purple");
});

test.describe("without JavaScript", () => {
  test.use({ javaScriptEnabled: false });
  test("purple shows and the switcher is hidden", async ({ page }) => {
    await page.goto("/");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "purple");
    await expect(page.locator("html")).toHaveClass(/no-js/);
    await expect(page.locator(".theme-switcher").first()).toBeHidden();
  });
});

test("shell.html keeps the Worker template markers", async ({ request }) => {
  const res = await request.get("/shell.html");
  expect(res.ok()).toBe(true);
  const html = await res.text();
  expect(html).toContain("<title>{{TITLE}} · i love train</title>");
  expect(html).toContain('<meta name="robots" content="noindex">');
  expect(html).toMatch(/<main id="main"[^>]*><!--PAGE-CONTENT--><\/main>/);
});
