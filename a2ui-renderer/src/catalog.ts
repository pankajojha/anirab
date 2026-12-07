// The A2UI_Catalog components (Req 15.3, 15.6). Each renderer turns one
// node's data-only props into DOM and returns the element plus an optional
// slot that receives the node's rendered children.
//
// Deal and Availability_Status are always shown as text (a label, plus an
// aria-hidden symbol) and as color via a CSS modifier class (Req 15.6).

import { arr, bool, el, fact, formatTimestamp, num, obj, safeHttpsUrl, str, strings } from "./dom";
import type { ComponentName, Json, Props, ToolAction } from "./types";

export interface RenderContext {
  /** Run a card action (MCP Apps `tools/call`). */
  onAction(action: ToolAction): void;
  /** Open an external https URL through the host, if it supports it. Returns true when handled. */
  openLink?(url: string): boolean;
}

export interface Rendered {
  el: HTMLElement;
  /** Where children go; `null` places them after `el` as siblings. */
  slot: HTMLElement | null;
}

type Renderer = (props: Props, ctx: RenderContext) => Rendered;

export const INDICATIVE_FALLBACK = "Prices are indicative. The final fare is set on the operator website.";

const AVAILABILITY: Record<string, { label: string; symbol: string }> = {
  available: { label: "Available", symbol: "✓" },
  limited: { label: "Limited availability", symbol: "!" },
  sold_out: { label: "Sold out", symbol: "✕" },
  unknown: { label: "Availability unknown", symbol: "?" },
};

function availabilityKey(v: string): string {
  return v in AVAILABILITY ? v : "unknown";
}

/** Availability_Status as symbol + text label + color class. */
export function statusBadge(status: string, label: string): HTMLElement {
  const key = availabilityKey(status);
  const badge = el("span", `status status--${key.replace("_", "-")}`);
  badge.dataset.availability = key;
  badge.append(el("span", "status__icon", AVAILABILITY[key].symbol), el("span", "status__label", label || AVAILABILITY[key].label));
  badge.firstElementChild!.setAttribute("aria-hidden", "true");
  return badge;
}

/** Deal badge: text "Deal −NN%" plus color. */
export function dealBadge(text: string, savingsPct?: number): HTMLElement {
  const label = text || (savingsPct !== undefined ? `Deal −${Math.round(savingsPct)}%` : "Deal");
  const badge = el("span", "deal");
  badge.dataset.deal = "true";
  const icon = el("span", "deal__icon", "★");
  icon.setAttribute("aria-hidden", "true");
  badge.append(icon, el("span", "deal__label", label));
  return badge;
}

/** External link: https only, new tab, `rel="noopener noreferrer"` (Req 5.3, 5.4). */
export function externalLink(link: Json | undefined, ctx: RenderContext, fallbackLabel: string): HTMLElement | null {
  const l = obj(link);
  if (!l) return null;
  const url = safeHttpsUrl(l.url);
  if (!url) return null;
  const a = el("a", "link", str(l, "label") || fallbackLabel);
  a.href = url;
  a.target = "_blank";
  a.rel = "noopener noreferrer";
  a.addEventListener("click", (ev) => {
    // Sandboxed MCP App frames usually lack `allow-popups`; prefer the host.
    if (ctx.openLink?.(url)) ev.preventDefault();
  });
  return a;
}

export function parseAction(v: Json | undefined): ToolAction | null {
  const a = obj(v);
  if (!a || typeof a.tool !== "string" || !/^[A-Za-z0-9_.-]{1,64}$/.test(a.tool)) return null;
  return { tool: a.tool, arguments: obj(a.arguments) ?? {} };
}

function actionButton(label: string, v: Json | undefined, ctx: RenderContext): HTMLElement | null {
  const action = parseAction(v);
  if (!action) return null;
  const b = el("button", "action", label);
  b.type = "button";
  b.dataset.tool = action.tool;
  b.addEventListener("click", () => ctx.onAction(action));
  return b;
}

const Text: Renderer = (p) => {
  const variant = str(p, "variant");
  if (variant === "heading") {
    const section = el("section", "group");
    section.append(el("h2", "heading", str(p, "text")));
    const slot = el("div", "group__items");
    section.append(slot);
    return { el: section, slot };
  }
  const e = el("p", variant === "note" ? "note" : "text", str(p, "text"));
  if (variant) e.dataset.variant = variant;
  return { el: e, slot: null };
};

const TrainCard: Renderer = (p, ctx) => {
  const card = el("article", "card card--train");
  if (bool(p, "has_deal")) card.classList.add("card--deal");
  const head = el("header", "card__head");
  head.append(el("h3", "card__title", str(p, "name") || "Not available"));
  const sub = [str(p, "operator"), str(p, "type_label")].filter(Boolean).join(" · ");
  if (sub) head.append(el("p", "card__sub", sub));
  card.append(head);

  const facts = el("dl", "facts");
  fact(facts, "Top speed", str(p, "top_speed"));
  fact(facts, "Introduced", str(p, "introduced"));
  fact(facts, "Countries", strings(p.countries).join(", "));
  const comfort = obj(p.comfort);
  if (comfort) {
    const src = str(comfort, "source");
    fact(facts, "Comfort", str(comfort, "text") + (src ? ` (${src})` : ""));
  }
  card.append(facts);

  const avail = strings(p.availability);
  if (avail.length > 0 || str(p, "availability_label")) {
    card.append(statusBadge(avail.includes("available") ? "available" : avail[0] ?? "unknown", str(p, "availability_label")));
  }

  const features = strings(p.features);
  if (features.length > 0) {
    const ul = el("ul", "features");
    ul.setAttribute("aria-label", "Onboard features");
    for (const f of features) ul.append(el("li", undefined, f));
    card.append(ul);
  }

  const classes = arr(p.service_classes).map(obj).filter((c): c is Props => !!c);
  if (classes.length > 0) {
    const list = el("ul", "classes");
    list.setAttribute("aria-label", "Service classes");
    for (const c of classes) {
      const li = el("li");
      li.append(el("strong", undefined, str(c, "name")));
      const desc = str(c, "description");
      if (desc) li.append(el("span", undefined, ` — ${desc}`));
      const amen = strings(c.amenities);
      if (amen.length) li.append(el("span", "muted", ` (${amen.join(", ")})`));
      list.append(li);
    }
    card.append(list);
  }

  const slot = el("div", "card__body");
  card.append(slot);

  card.append(el("p", "note", str(p, "price_note") || INDICATIVE_FALLBACK));
  const actions = el("div", "card__actions");
  const link = externalLink(p.operator_link, ctx, "Operator website");
  if (link) actions.append(link);
  const btn = actionButton("View details", p.action, ctx);
  if (btn) actions.append(btn);
  if (actions.childElementCount) card.append(actions);
  return { el: card, slot };
};

const CountrySummary: Renderer = (p) => {
  const section = el("section", "group group--country");
  const h = el("h2", "heading");
  const flag = str(p, "flag");
  if (flag) {
    const f = el("span", "flag", flag);
    f.setAttribute("aria-hidden", "true");
    h.append(f, document.createTextNode(" "));
  }
  h.append(document.createTextNode(str(p, "name") || str(p, "code")));
  section.append(h);
  const trains = num(p, "train_count") ?? 0;
  const projects = num(p, "project_count") ?? 0;
  section.append(
    el(
      "p",
      "card__sub",
      `${trains} ${trains === 1 ? "train" : "trains"} · ${projects} ${projects === 1 ? "project" : "projects"} in development`,
    ),
  );
  const slot = el("div", "group__items");
  section.append(slot);
  return { el: section, slot };
};

const DealBadge: Renderer = (p) => ({ el: dealBadge(str(p, "text") || str(p, "label"), num(p, "savings_pct")), slot: null });

const PriceCell: Renderer = (p, ctx) => {
  const cell = el("div", "price");
  if (bool(p, "is_deal")) cell.classList.add("price--deal");
  const title = [str(p, "train"), str(p, "route"), str(p, "service_class")].filter(Boolean).join(" · ");
  if (title) cell.append(el("p", "price__title", title));
  const line = el("p", "price__line");
  line.append(el("span", "price__amount", str(p, "text") || "Price not available"));
  line.append(statusBadge(str(p, "availability"), str(p, "availability_label")));
  cell.append(line);
  const slot = el("div", "price__badges");
  cell.append(slot);
  const retrieved = str(p, "retrieved_at");
  if (retrieved) cell.append(el("p", "muted", `Retrieved ${formatTimestamp(retrieved)}`));
  if (bool(p, "stale")) cell.append(el("p", "stale", str(p, "stale_label") || "price may be outdated"));
  const btn = actionButton("View train", p.action, ctx);
  if (btn) cell.append(btn);
  return { el: cell, slot };
};

const RouteList: Renderer = (p) => {
  const section = el("section", "routes");
  section.append(el("h3", "card__title", "Routes"));
  const list = el("ul", "routes__list");
  for (const r of arr(p.routes).map(obj)) {
    if (!r) continue;
    const li = el("li", "route");
    const label = str(r, "label") || [str(r, "origin"), str(r, "destination")].filter(Boolean).join(" → ");
    li.append(el("strong", undefined, label));
    const dur = str(r, "duration");
    if (dur) li.append(el("span", "muted", ` · ${dur}`));
    const stations = strings(r.stations);
    if (stations.length) {
      const ol = el("ol", "stations");
      ol.setAttribute("aria-label", `Stations: ${label}`);
      for (const s of stations) ol.append(el("li", undefined, s));
      li.append(ol);
    }
    list.append(li);
  }
  section.append(list);
  return { el: section, slot: null };
};

const PROJECT_STATUS = new Set(["announced", "under_construction", "testing", "delayed"]);

const ProjectCard: Renderer = (p, ctx) => {
  const card = el("article", "card card--project");
  const head = el("header", "card__head");
  head.append(el("h3", "card__title", str(p, "name") || "Not available"));
  const sub = [str(p, "country_name") || str(p, "country"), str(p, "sponsor")].filter(Boolean).join(" · ");
  if (sub) head.append(el("p", "card__sub", sub));
  card.append(head);
  const status = str(p, "status");
  const s = el("span", `project-status project-status--${PROJECT_STATUS.has(status) ? status.replace("_", "-") : "unknown"}`, str(p, "status_label") || status);
  card.append(s);
  const facts = el("dl", "facts");
  fact(facts, "Planned type", str(p, "planned_type_label"));
  fact(facts, "Planned top speed", str(p, "planned_top_speed"));
  const ends = strings(p.endpoints);
  fact(facts, "Route", ends.join(" → "));
  fact(facts, "Construction start", str(p, "construction_start") || "TBA");
  const original = str(p, "original_planned_completion");
  const planned = str(p, "planned_completion") || "TBA";
  fact(facts, "Planned completion", original ? `${planned} (originally ${original})` : planned);
  card.append(facts);
  const link = externalLink(p.project_link, ctx, "Official project page");
  if (link) {
    const actions = el("div", "card__actions");
    actions.append(link);
    card.append(actions);
  }
  return { el: card, slot: null };
};

export const COMPONENTS: Record<ComponentName, Renderer> = {
  TrainCard,
  CountrySummary,
  DealBadge,
  RouteList,
  ProjectCard,
  PriceCell,
  Text,
};
