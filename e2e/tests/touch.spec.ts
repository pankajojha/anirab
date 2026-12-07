// Touch pan and pinch zoom on the World_Map and Route_Map (Req 12.4).
// Multi-touch input needs CDP `Input.dispatchTouchEvent`, so this spec runs
// on Chromium-based projects only (Playwright's WebKit has tap only).
import type { CDPSession, Page } from "@playwright/test";
import { expect, test, waitForRouteMap, waitForWorldMap, zoomOf } from "./support/page-health";

test.use({ hasTouch: true });

type Pt = { x: number; y: number };

async function touch(cdp: CDPSession, type: "touchStart" | "touchMove" | "touchEnd", points: Pt[]) {
  await cdp.send("Input.dispatchTouchEvent", {
    type,
    touchPoints: points.map((p, id) => ({ x: p.x, y: p.y, id, radiusX: 1, radiusY: 1, force: 1 })),
  });
}

async function center(page: Page, svg: string): Promise<Pt> {
  const el = page.locator(svg);
  await el.scrollIntoViewIfNeeded();
  const box = (await el.boundingBox())!;
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

async function pinchOut(cdp: CDPSession, c: Pt) {
  const at = (d: number): Pt[] => [
    { x: c.x - d, y: c.y },
    { x: c.x + d, y: c.y },
  ];
  await touch(cdp, "touchStart", at(20));
  for (let d = 30; d <= 90; d += 10) await touch(cdp, "touchMove", at(d));
  await touch(cdp, "touchEnd", []);
}

async function pan(cdp: CDPSession, c: Pt, dx: number, dy: number) {
  await touch(cdp, "touchStart", [c]);
  for (let i = 1; i <= 6; i++) await touch(cdp, "touchMove", [{ x: c.x + (dx * i) / 6, y: c.y + (dy * i) / 6 }]);
  await touch(cdp, "touchEnd", []);
}

async function expectPinchAndPan(page: Page, svg: string, layer: string) {
  const cdp = await page.context().newCDPSession(page);
  const transform = () => page.locator(layer).getAttribute("transform");
  expect(zoomOf(await transform()).k).toBe(1);

  const c = await center(page, svg);
  await pinchOut(cdp, c);
  await expect.poll(async () => zoomOf(await transform()).k).toBeGreaterThan(1.5);
  const zoomed = zoomOf(await transform());

  await pan(cdp, c, -60, -30);
  await expect.poll(async () => zoomOf(await transform()).x).toBeLessThan(zoomed.x - 10);
  const panned = zoomOf(await transform());
  expect(panned.k).toBeCloseTo(zoomed.k, 5);
  expect(panned.y).toBeLessThan(zoomed.y);
}

test.beforeEach(({ browserName }) => {
  test.skip(browserName !== "chromium", "multi-touch needs the Chromium DevTools protocol");
});

test("World_Map supports pinch zoom and touch pan", async ({ page }) => {
  await page.goto("/");
  await waitForWorldMap(page);
  await expect(page.locator("#world-map-svg")).toHaveCSS("touch-action", "none");
  await expectPinchAndPan(page, "#world-map-svg", "#world-map-layer");
});

test("Route_Map supports pinch zoom and touch pan", async ({ page }) => {
  await page.goto("/country/de");
  await waitForRouteMap(page);
  await expect(page.locator("#route-map-svg")).toHaveCSS("touch-action", "none");
  await expectPinchAndPan(page, "#route-map-svg", "#route-map-layer");
});
