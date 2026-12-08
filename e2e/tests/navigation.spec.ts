// Country index navigation (Req 1.3) and the CloudFront emulation the other
// specs rely on (index.html rewrite, 404 page, CSP, fresh prices fixture).
import { CSP_EXPECTED } from "./support/csp";
import { expect, test } from "./support/page-health";

test("selecting a country in the index opens its Country_Page", async ({ page }) => {
  await page.goto("/");
  const links = page.locator("#countries a[href^='/country/']");
  expect(await links.count()).toBeGreaterThan(1);

  const link = page.locator("#countries a[href='/country/jp']");
  await expect(link).toContainText("Japan");
  await link.click();
  await expect(page).toHaveURL(/\/country\/jp$/);
  await expect(page.locator("h1")).toContainText("Japan");
});

test("every country in the index has a Country_Page", async ({ page, request }) => {
  await page.goto("/");
  const hrefs = await page.locator("#countries a[href^='/country/']").evaluateAll((as) =>
    as.map((a) => a.getAttribute("href")!),
  );
  for (const href of hrefs) {
    const res = await request.get(href);
    expect(res.status(), href).toBe(200);
    expect(await res.text(), href).toContain(`data-country="${href.split("/").pop()!.toUpperCase()}"`);
  }
});

test("server emulates CloudFront: CSP header, 404 page, fresh prices", async ({ page, request, health }) => {
  // Checks the local fixture server (strict CSP, a seeded deal). A deployed
  // site is covered by `make smoke` instead.
  test.skip(!!process.env.BASE_URL, "local e2e server only");
  const home = await request.get("/");
  expect(home.headers()["content-security-policy"]).toBe(CSP_EXPECTED);

  health.allow.push(/status of 404/);
  const res = await page.goto("/no-such-page-16-1");
  expect(res?.status()).toBe(404);
  await expect(page.locator("h1")).toBeVisible();

  const prices = await (await request.get("/data/prices.json")).json();
  expect(prices.schema_version).toBe(1);
  expect(prices.records.some((r: { is_deal: boolean }) => r.is_deal)).toBe(true);
  const age = Date.now() - Date.parse(prices.records[0].retrieved_at);
  expect(age).toBeLessThan(48 * 3600 * 1000);
});
