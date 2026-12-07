// Req 15.3, 15.5, 15.6: catalog components render, unknown components are
// skipped, Deal / Availability_Status use text plus color, strings stay text.

import { afterEach, describe, expect, it } from "vitest";
import { CATALOG, type ToolAction } from "../src/types";
import { components, FIXTURES, INDICATIVE, render } from "./helpers";

afterEach(() => document.body.replaceChildren());

describe("catalog components", () => {
  it("renders every A2UI_Catalog component from the core fixtures", () => {
    const seen = new Set<string>();
    for (const [name, payload] of Object.entries(FIXTURES)) {
      const { root, skipped } = render(payload);
      expect(skipped, name).toEqual([]);
      components(root).forEach((c) => seen.add(c));
    }
    expect([...seen].sort()).toEqual([...CATALOG].sort());
  });

  it("TrainCard shows the indicative-price note and a safe operator link", () => {
    const { root } = render(FIXTURES.trains);
    const cards = root.querySelectorAll<HTMLElement>('[data-component="TrainCard"]');
    expect(cards).toHaveLength(2);
    for (const card of cards) {
      expect([...card.querySelectorAll(".note")].map((n) => n.textContent)).toContain(INDICATIVE);
      const link = card.querySelector<HTMLAnchorElement>("a.link")!;
      expect(link).not.toBeNull();
      expect(link.href.startsWith("https://")).toBe(true);
      expect(link.target).toBe("_blank");
      expect(link.rel).toBe("noopener noreferrer");
    }
    const [tgv, ice] = cards;
    expect(tgv.querySelector("a.link")!.textContent).toBe("Official booking page");
    expect(ice.querySelector("a.link")!.textContent).toBe("Operator website");
    expect(ice.querySelector<HTMLAnchorElement>("a.link")!.href).toBe("https://rail.example/");
  });

  it("TrainCard falls back to the note text when price_note is missing", () => {
    const { root } = render({ root: { component: "TrainCard", props: { name: "X" } } });
    expect(root.querySelector(".note")!.textContent).toBe(INDICATIVE);
  });

  it("train detail shows facts, prices, staleness, and the station list", () => {
    const { root } = render(FIXTURES.trainDetail);
    const text = root.textContent!;
    expect(text).toContain("TGV inOui");
    expect(text).toContain("320 km/h (199 mph)");
    expect(text).toContain("4/5 (Seat61)");
    expect(text).toContain("EUR 39.00–89.00");
    expect(text).toContain("price may be outdated");
    const stations = [...root.querySelectorAll(".stations li")].map((li) => li.textContent);
    expect(stations).toEqual(["Paris Est", "Strasbourg", "Frankfurt (Main) Hbf"]);
  });

  it("missing prices show 'Price not available' and unknown availability", () => {
    const { root } = render(FIXTURES.trainsNoPrices);
    const cells = root.querySelectorAll('[data-component="PriceCell"]');
    expect(cells).toHaveLength(2);
    for (const cell of cells) {
      expect(cell.querySelector(".price__amount")!.textContent).toBe("Price not available");
      expect(cell.querySelector(".status--unknown .status__label")!.textContent).toBe("Availability unknown");
    }
    expect(root.querySelector('[data-component="DealBadge"]')).toBeNull();
  });

  it("CountrySummary and ProjectCard render their data", () => {
    const { root } = render(FIXTURES.country);
    const summary = root.querySelector('[data-component="CountrySummary"]')!;
    expect(summary.querySelector("h2")!.textContent).toContain("France");
    expect(summary.textContent).toContain("2 trains · 1 project in development");
    const project = root.querySelector('[data-component="ProjectCard"]')!;
    expect(project.textContent).toContain("Bordeaux → Toulouse");
    expect(project.textContent).toContain("2032 (originally 2030-06)");
    expect(project.querySelector(".project-status--under-construction")!.textContent).toBe("Under construction");
    const link = project.querySelector<HTMLAnchorElement>("a.link")!;
    expect(link.rel).toBe("noopener noreferrer");
    expect(link.target).toBe("_blank");
  });

  it("ProjectCard shows TBA for unknown dates", () => {
    const { root } = render({ root: { component: "ProjectCard", props: { name: "P", status: "announced" } } });
    expect(root.textContent).toContain("Construction start");
    expect(root.querySelectorAll("dd")[0].textContent).toBe("TBA");
  });
});

describe("unknown components (Req 15.5)", () => {
  it("skips the unknown node and renders its children and siblings", () => {
    const payload = {
      root: {
        component: "Text",
        props: { variant: "heading", text: "Results" },
        children: [
          { component: "Carousel", props: {}, children: [{ component: "TrainCard", props: { name: "Inner" } }] },
          { component: "TrainCard", props: { name: "Sibling" } },
          { component: "Text", props: { text: "after" } },
        ],
      },
    };
    const { root, skipped } = render(payload);
    expect(skipped).toEqual(["Carousel"]);
    expect([...root.querySelectorAll(".card__title")].map((t) => t.textContent)).toEqual(["Inner", "Sibling"]);
    expect(root.textContent).toContain("after");
    expect(root.querySelector("[data-component='Carousel']")).toBeNull();
  });

  it("an unknown root still renders its catalog children", () => {
    const { root, skipped } = render({ root: { component: "Grid", children: [{ component: "DealBadge", props: { text: "Deal −10%" } }] } });
    expect(skipped).toEqual(["Grid"]);
    expect(root.querySelector(".deal__label")!.textContent).toBe("Deal −10%");
  });
});

describe("Deal and Availability_Status as text plus color (Req 15.6)", () => {
  it("deal rows carry a Deal text badge and a deal color class", () => {
    const { root } = render(FIXTURES.deals);
    const cells = root.querySelectorAll<HTMLElement>('[data-component="PriceCell"]');
    expect(cells).toHaveLength(2);
    expect([...cells].map((c) => c.querySelector(".deal__label")!.textContent)).toEqual(["Deal −31%", "Deal −22%"]);
    for (const c of cells) expect(c.classList.contains("price--deal")).toBe(true);
  });

  it.each([
    ["available", "Available", "status--available"],
    ["limited", "Limited availability", "status--limited"],
    ["sold_out", "Sold out", "status--sold-out"],
    ["unknown", "Availability unknown", "status--unknown"],
    ["bogus", "Availability unknown", "status--unknown"],
  ])("availability %s shows label %s with class %s", (availability, label, cls) => {
    const { root } = render({ root: { component: "PriceCell", props: { text: "EUR 1.00", availability } } });
    const badge = root.querySelector<HTMLElement>(".status")!;
    expect(badge.classList.contains(cls)).toBe(true);
    expect(badge.querySelector(".status__label")!.textContent).toBe(label);
    expect(badge.querySelector(".status__icon")!.getAttribute("aria-hidden")).toBe("true");
  });

  it("TrainCard with a deal gets a deal class and a Deal badge", () => {
    const { root } = render(FIXTURES.trains);
    const tgv = root.querySelector<HTMLElement>('[data-component="TrainCard"]')!;
    expect(tgv.classList.contains("card--deal")).toBe(true);
    expect(tgv.querySelector(".deal__label")!.textContent).toBe("Deal −22%");
    expect(tgv.querySelector(".status__label")!.textContent).toBe("Available, Limited availability");
  });
});

describe("data-only rendering (Req 15.2)", () => {
  it("renders markup in strings as text without creating elements", () => {
    const evil = '<img src=x onerror="alert(1)"><script>alert(2)</script>';
    const { root } = render({
      root: {
        component: "TrainCard",
        props: { name: evil, operator: evil, features: [evil] },
        children: [{ component: "Text", props: { text: evil } }],
      },
    });
    expect(root.querySelector("img, script")).toBeNull();
    expect(root.querySelector(".card__title")!.textContent).toBe(evil);
    expect(root.querySelector(".features li")!.textContent).toBe(evil);
  });

  it.each(["javascript:alert(1)", "http://rail.example/", "data:text/html,<b>x</b>", "//rail.example/", "not a url"])(
    "drops non-https link %s",
    (url) => {
      const { root } = render({
        root: { component: "TrainCard", props: { name: "X", operator_link: { url, label: "Go" } } },
      });
      expect(root.querySelector("a")).toBeNull();
    },
  );

  it("drops actions whose tool name is not a plain identifier", () => {
    const { root } = render({
      root: { component: "TrainCard", props: { name: "X", action: { tool: "get_train()<x>", arguments: {} } } },
    });
    expect(root.querySelector("button")).toBeNull();
  });

  it("card action buttons report the data-only action", () => {
    const actions: ToolAction[] = [];
    const { root } = render(FIXTURES.trains, actions);
    root.querySelector<HTMLButtonElement>('[data-component="TrainCard"] button.action')!.click();
    expect(actions).toEqual([{ tool: "get_train", arguments: { slug: "tgv" } }]);
  });
});
