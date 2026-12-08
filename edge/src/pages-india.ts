// HTML bodies for the India timetable pages. Each renderer returns
// `{ title, body, status? }`; the shell (shell.ts) wraps it in the site chrome.
// All dynamic text goes through `escapeHtml`. No inline scripts or styles.
import { SLUG_LABEL, aboutForType, brandSlug } from "./brands.ts";
import { escapeHtml as e } from "./html.ts";
import {
  SOURCE,
  type BetweenRow,
  type Station,
  type StationTrain,
  type Stop,
  type TrainRow,
} from "./timetable.ts";
import { PAGE_SIZE, TYPE_SORTS, typeForDb, type TypeCount, type TypeInfo, type TypeSort, type TypeTrain } from "./types.ts";

export interface Page {
  title: string;
  body: string;
  status?: number;
}

const time = (t: string | null) => (t ? e(t) : '<span class="tt-muted">–</span>');
const day = (d: number | null) => (d == null ? '<span class="tt-muted">–</span>' : e(d));
export const duration = (min: number | null) => (min == null ? "–" : `${Math.floor(min / 60)}h ${String(min % 60).padStart(2, "0")}m`);
const trainLink = (n: string, label = n) => `<a class="tt-link" href="/in/train/${encodeURIComponent(n)}">${e(label)}</a>`;
const stationLink = (c: string, label: string) => `<a class="tt-link" href="/in/station/${encodeURIComponent(c)}">${e(label)}</a>`;

/** The dataset label shown on every page. */
export function sourceNote(): string {
  return (
    `<p class="tt-muted text-sm">Timetable data: <strong>${e(SOURCE.snapshot)} snapshot, not current</strong>. ` +
    `Source: <a class="tt-link" href="${e(SOURCE.url)}" rel="noopener">${e(SOURCE.name)}</a>, licence ${e(SOURCE.license)}. ` +
    `Trains, stops and times may have changed since.</p>`
  );
}

function region(label: string, table: string): string {
  return `<div class="tt-table-wrap" role="region" tabindex="0" aria-label="${e(label)}">${table}</div>`;
}

function mapLink(s: Station | undefined): string {
  if (!s || s.lat == null || s.lon == null) return '<span class="tt-muted">–</span>';
  return `<a class="tt-link" href="https://www.openstreetmap.org/?mlat=${s.lat}&amp;mlon=${s.lon}#map=13/${s.lat}/${s.lon}" rel="noopener">Map<span class="sr-only"> of ${e(s.name)}</span></a>`;
}

function searchForms(values: { from?: string; to?: string } = {}): string {
  return `<div class="tt-grid">
<form class="tt-card" action="/in/train" method="get" role="search" aria-label="Find a train by number">
<h2 class="text-lg font-semibold">Train number</h2>
<label for="tt-number" class="block text-sm">Five-digit number, for example 12951</label>
<input id="tt-number" name="number" inputmode="numeric" pattern="[0-9]{5}" maxlength="5" required class="mt-1 w-full rounded-md border border-border bg-background px-3 py-2">
<button type="submit" class="mt-3 rounded-md bg-primary px-4 py-2 text-primary-foreground">Show timetable</button>
</form>
<form class="tt-card" action="/in/between" method="get" role="search" aria-label="Trains between two stations">
<h2 class="text-lg font-semibold">Between stations</h2>
<label for="tt-from" class="block text-sm">From (code or name)</label>
<input id="tt-from" name="from" required maxlength="40" value="${e(values.from ?? "")}" class="mt-1 w-full rounded-md border border-border bg-background px-3 py-2">
<label for="tt-to" class="mt-2 block text-sm">To (code or name)</label>
<input id="tt-to" name="to" required maxlength="40" value="${e(values.to ?? "")}" class="mt-1 w-full rounded-md border border-border bg-background px-3 py-2">
<button type="submit" class="mt-3 rounded-md bg-primary px-4 py-2 text-primary-foreground">Find trains</button>
</form>
<form class="tt-card" action="/in/search" method="get" role="search" aria-label="Search trains and stations">
<h2 class="text-lg font-semibold">Search</h2>
<label for="tt-q" class="block text-sm">Train name or number, station name or code</label>
<input id="tt-q" name="q" required maxlength="40" class="mt-1 w-full rounded-md border border-border bg-background px-3 py-2">
<button type="submit" class="mt-3 rounded-md bg-primary px-4 py-2 text-primary-foreground">Search</button>
</form>
</div>`;
}

const typeUrl = (slug: string, query = "") => `/in/type/${encodeURIComponent(slug)}${query}`;
const plural = (n: number, one: string, many: string) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;
const ABOUT_LINK = "About this service, photos and videos →";
/** Links to catalog pages (`/train/{slug}`) for the given slugs. One slug gets the plain text, several get the service name. */
function aboutLinks(slugs: readonly string[]): string {
  if (!slugs.length) return "";
  const link = (slug: string) =>
    `<a class="tt-link" href="/train/${encodeURIComponent(slug)}">${slugs.length > 1 ? `${e(SLUG_LABEL[slug] ?? slug)}: ` : ""}${ABOUT_LINK}</a>`;
  return slugs.length === 1 ? `<p>${link(slugs[0]!)}</p>` : `<ul class="tt-card space-y-1">${slugs.map((x) => `<li>${link(x)}</li>`).join("")}</ul>`;
}
function typeGrid(types: TypeCount[]): string {
  return `<div class="tt-grid">${types
    .map(
      (t) =>
        `<div class="tt-card"><h3 class="text-lg font-semibold"><a class="tt-link" href="${typeUrl(t.slug)}">${e(t.label)}</a></h3>` +
        `<p><span class="tt-badge">${e(plural(t.trains, "train", "trains"))}</span></p><p class="tt-muted">${e(t.description)}</p></div>`,
    )
    .join("")}</div>`;
}
export function homePage(error?: string, types?: TypeCount[]): Page {
  return {
    title: "India train timetables",
    status: error ? 400 : 200,
    body: `<section class="tt-hero">
<h1 class="text-3xl font-bold">India train timetables</h1>
<p>Every stop, arrival, departure and day for more than 5,000 Indian Railways trains.</p>
${sourceNote()}
${error ? `<p role="alert" class="font-semibold">${e(error)}</p>` : ""}
</section>
${types ? `<section aria-labelledby="tt-types-h"><h2 id="tt-types-h" class="text-xl font-semibold">Browse by type</h2>${typeGrid(types)}<p><a class="tt-link" href="/in/types">All train types</a></p></section>` : ""}
${searchForms()}`,
  };
}

export function searchPage(q: string, r: { trains: { number: string; name: string; from: string; to: string }[]; stations: { code: string; name: string; state: string; trains: number }[] }): Page {
  const trains = r.trains.length
    ? `<ul class="tt-card space-y-1">${r.trains.map((t) => `<li>${trainLink(t.number, `${t.number} ${t.name}`)} <span class="tt-muted">${e(t.from)} → ${e(t.to)}</span></li>`).join("")}</ul>`
    : '<p class="tt-muted">No trains found.</p>';
  const stations = r.stations.length
    ? `<ul class="tt-card space-y-1">${r.stations.map((s) => `<li>${stationLink(s.code, `${s.name} (${s.code})`)} <span class="tt-muted">${e(s.state)} ${e(s.trains)} trains</span></li>`).join("")}</ul>`
    : '<p class="tt-muted">No stations found.</p>';
  return {
    title: `Search: ${q}`,
    body: `<h1 class="text-2xl font-bold">Search results for “${e(q)}”</h1>${sourceNote()}
<h2 class="mt-4 text-xl font-semibold">Trains</h2>${trains}
<h2 class="mt-4 text-xl font-semibold">Stations</h2>${stations}
<p><a class="tt-link" href="/in">Back to India timetables</a></p>`,
  };
}

export function trainPage(train: TrainRow, stops: Stop[], stations: Map<string, Station>): Page {
  const name = (c: string) => stations.get(c)?.name ?? c;
  const rows = stops
    .map((s, i) => {
      const st = stations.get(s.c);
      return `<tr><td>${i + 1}</td><th scope="row" class="text-left font-normal">${stationLink(s.c, name(s.c))} <span class="tt-muted">${e(s.c)}</span></th><td>${time(s.a)}</td><td>${time(s.d)}</td><td>${day(s.day)}</td><td>${mapLink(st)}</td></tr>`;
    })
    .join("");
  const kind = typeForDb(train.type);
  const badges = [
    kind ? `<a class="tt-badge tt-link" href="${typeUrl(kind.slug)}">${e(train.type || kind.label)}</a>` : train.type ? `<span class="tt-badge">${e(train.type)}</span>` : "",
    ...[train.zone ? `Zone ${train.zone}` : null, ...train.classes].filter((x): x is string => !!x).map((b) => `<span class="tt-badge">${e(b)}</span>`),
  ]
    .filter(Boolean)
    .join(" ");
  const brand = brandSlug(train.name);
  return {
    title: `${train.number} ${train.name}`,
    body: `<nav aria-label="Breadcrumb"><a class="tt-link" href="/in">India timetables</a></nav>
<h1 class="text-2xl font-bold">${e(train.number)} ${e(train.name)}</h1>
<p>${badges}</p>
${brand ? aboutLinks([brand]) : ""}
<div class="tt-card">
<p>${train.from_code ? stationLink(train.from_code, name(train.from_code)) : "–"} → ${train.to_code ? stationLink(train.to_code, name(train.to_code)) : "–"}</p>
<p class="tt-muted">Departs ${e(train.departs ?? "–")}, arrives ${e(train.arrives ?? "–")}, ${e(duration(train.duration_min))}, ${e(train.distance_km ?? "–")} km, ${e(train.stop_count)} stops${train.return_number ? `, return train ${trainLink(train.return_number)}` : ""}</p>
</div>
${sourceNote()}
${region(`Stops of train ${train.number}`, `<table class="tt-table"><caption class="sr-only">Stops of ${e(train.name)}</caption><thead><tr><th scope="col">#</th><th scope="col">Station</th><th scope="col">Arrives</th><th scope="col">Departs</th><th scope="col">Day</th><th scope="col">Map</th></tr></thead><tbody>${rows}</tbody></table>`)}`,
  };
}

const SORTS = { dep: "Departure", number: "Number", name: "Name" } as const;
export type StationSort = keyof typeof SORTS;
export const parseSort = (v: string | null): StationSort => (v === "number" || v === "name" ? v : "dep");

export function stationPage(station: Station, trains: StationTrain[], sort: StationSort): Page {
  const rows = trains
    .map((t) => `<tr><th scope="row" class="text-left font-normal">${trainLink(t[0])}</th><td>${e(t[1])}</td><td>${time(t[3])}</td><td>${time(t[4])}</td><td>${day(t[5])}</td></tr>`)
    .join("");
  const sorts = (Object.keys(SORTS) as StationSort[])
    .map((k) => (k === sort ? `<strong>${SORTS[k]}</strong>` : `<a class="tt-link" href="/in/station/${encodeURIComponent(station.code)}?sort=${k}">${SORTS[k]}</a>`))
    .join(" · ");
  return {
    title: `${station.name} (${station.code}) trains`,
    body: `<nav aria-label="Breadcrumb"><a class="tt-link" href="/in">India timetables</a></nav>
<h1 class="text-2xl font-bold">${e(station.name)} <span class="tt-muted">${e(station.code)}</span></h1>
<p class="tt-muted">${[station.state, station.zone ? `Zone ${station.zone}` : null].filter(Boolean).map(e).join(", ")} ${mapLink(station)}</p>
${sourceNote()}
<p>${e(trains.length)} trains stop here. Sort by: ${sorts}</p>
${region(`Trains at ${station.name}`, `<table class="tt-table"><caption class="sr-only">Trains at ${e(station.name)}</caption><thead><tr><th scope="col">Number</th><th scope="col">Train</th><th scope="col">Arrives</th><th scope="col">Departs</th><th scope="col">Day</th></tr></thead><tbody>${rows}</tbody></table>`)}`,
  };
}

export function betweenPage(from: Station, to: Station, rows: BetweenRow[]): Page {
  const body = rows
    .map(
      (r) =>
        `<tr><th scope="row" class="text-left font-normal">${trainLink(r.number)}</th><td>${e(r.name)}</td><td>${time(r.departs)}</td><td>${time(r.arrives)}</td><td>${e(duration(r.duration_min))}</td><td>${e(r.stops_between)}</td></tr>`,
    )
    .join("");
  return {
    title: `Trains from ${from.name} to ${to.name}`,
    body: `<nav aria-label="Breadcrumb"><a class="tt-link" href="/in">India timetables</a></nav>
<h1 class="text-2xl font-bold">${stationLink(from.code, from.name)} → ${stationLink(to.code, to.name)}</h1>
${sourceNote()}
<p>${e(rows.length)} trains stop at both stations in this order.</p>
${rows.length ? region(`Trains from ${from.name} to ${to.name}`, `<table class="tt-table"><caption class="sr-only">Trains from ${e(from.name)} to ${e(to.name)}</caption><thead><tr><th scope="col">Number</th><th scope="col">Train</th><th scope="col">Departs ${e(from.code)}</th><th scope="col">Arrives ${e(to.code)}</th><th scope="col">Run time</th><th scope="col">Stops between</th></tr></thead><tbody>${body}</tbody></table>`) : ""}`,
  };
}

export function typesPage(types: TypeCount[]): Page {
  return {
    title: "Train types in India",
    body: `<nav aria-label="Breadcrumb"><a class="tt-link" href="/in">India timetables</a></nav>
<h1 class="text-2xl font-bold">Train types in India</h1>
<p>${e(plural(types.reduce((n, t) => n + t.trains, 0), "train", "trains"))} in ${e(types.length)} categories. Pick one to list its trains.</p>
${sourceNote()}
${typeGrid(types)}`,
  };
}
interface TypeView {
  type: TypeInfo;
  trains: TypeTrain[];
  names: Map<string, string>;
  page: number;
  pages: number;
  total: number;
  sort: TypeSort;
}
/** Canonical query for a type page: defaults are left out so each view has one URL. */
export const typeQuery = (sort: TypeSort, page: number) => {
  const q = [sort === "number" ? "" : `sort=${sort}`, page > 1 ? `page=${page}` : ""].filter(Boolean).join("&");
  return q ? `?${q}` : "";
};
export function typePage(v: TypeView): Page {
  const { type, sort, page, pages } = v;
  const place = (c: string | null) => (c ? `${stationLink(c, v.names.get(c) ?? c)}` : '<span class="tt-muted">–</span>');
  const rows = v.trains
    .map(
      (t) =>
        `<tr><th scope="row" class="text-left font-normal">${trainLink(t.number)}</th><td>${e(t.name)}</td><td>${place(t.from_code)} → ${place(t.to_code)}</td><td>${time(t.departs)}</td><td>${time(t.arrives)}</td><td>${t.distance_km == null ? '<span class="tt-muted">–</span>' : `${e(t.distance_km)} km`}</td><td>${e(t.stop_count)}</td></tr>`,
    )
    .join("");
  const sorts = (Object.keys(TYPE_SORTS) as TypeSort[])
    .map((k) => (k === sort ? `<strong aria-current="true">${e(TYPE_SORTS[k].label)}</strong>` : `<a class="tt-link" href="${typeUrl(type.slug, typeQuery(k, 1))}">${e(TYPE_SORTS[k].label)}</a>`))
    .join(" · ");
  const step = (target: number, text: string, rel: string, label: string) =>
    target < 1 || target > pages
      ? `<span class="tt-muted" aria-disabled="true">${e(text)}</span>`
      : `<a class="tt-link" rel="${rel}" aria-label="${e(label)}" href="${typeUrl(type.slug, typeQuery(sort, target))}">${e(text)}</a>`;
  const nav = `<nav aria-label="Pagination">${step(page - 1, "← Previous", "prev", `Previous page, page ${page - 1} of ${pages}`)} <span>Page ${e(page)} of ${e(pages)}</span> ${step(page + 1, "Next →", "next", `Next page, page ${page + 1} of ${pages}`)}</nav>`;
  const shown = v.trains.length ? `Showing ${e((page - 1) * PAGE_SIZE + 1)}–${e((page - 1) * PAGE_SIZE + v.trains.length)} of ${e(v.total)}.` : "No trains of this type.";
  return {
    title: `${type.label} trains${page > 1 ? `, page ${page}` : ""}`,
    body: `<nav aria-label="Breadcrumb"><a class="tt-link" href="/in">India timetables</a> › <a class="tt-link" href="/in/types">Train types</a></nav>
<h1 class="text-2xl font-bold">${e(type.label)} trains</h1>
<p><span class="tt-badge">${e(plural(v.total, "train", "trains"))}</span> ${e(type.description)}</p>
${aboutLinks(aboutForType(type.slug))}
${sourceNote()}
<p>${shown} Sort by: ${sorts}</p>
${region(`${type.label} trains`, `<table class="tt-table"><caption class="sr-only">${e(type.label)} trains, sorted by ${e(TYPE_SORTS[sort].label)}</caption><thead><tr><th scope="col">Number</th><th scope="col">Name</th><th scope="col">From → To</th><th scope="col">Departs</th><th scope="col">Arrives</th><th scope="col">Distance</th><th scope="col">Stops</th></tr></thead><tbody>${rows}</tbody></table>`)}
${nav}`,
  };
}
export function notFoundPage(what: string): Page {
  return {
    title: "Not found",
    status: 404,
    body: `<h1 class="text-2xl font-bold">Not found</h1><p>${e(what)}</p>${sourceNote()}<p><a class="tt-link" href="/in">Back to India timetables</a></p>`,
  };
}

