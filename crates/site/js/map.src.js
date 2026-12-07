// Map interop module for the WorldMap and CountryMap islands.
//
// Bundled by esbuild (`npm run map`) into `assets/js/map.js`, a self-hosted
// ES module. The Rust islands inject it with `<script type="module" src>` (the
// CSP is `script-src 'self'`) and call it through `globalThis.TrainAtlasMap`.
//
// Responsibilities are split so Dioxus owns the DOM:
// - `geometry()` fetches self-hosted TopoJSON, projects it with d3-geo, and
//   returns path strings, areas, and centroids as JSON. The Rust island
//   renders the SVG, highlight classes, focus handling, and tooltips.
// - `attachZoom()` wires d3-zoom (mouse drag, touch pan, pinch) to an SVG and
//   writes the zoom transform to the layer's `transform` attribute (an SVG
//   attribute, not a style, so the CSP `style-src 'self'` holds).

import { geoArea, geoBounds, geoNaturalEarth1, geoPath } from "d3-geo";
import { select } from "d3-selection";
import { zoom, zoomIdentity } from "d3-zoom";
import { feature } from "topojson-client";

const ANTARCTICA = "010";
const topologies = new Map();
const zooms = new WeakMap();

function loadTopology(url) {
  if (!topologies.has(url)) {
    const pending = fetch(url, { credentials: "same-origin" }).then((r) => {
      if (!r.ok) throw new Error(`map data ${url}: HTTP ${r.status}`);
      return r.json();
    });
    pending.catch(() => topologies.delete(url));
    topologies.set(url, pending);
  }
  return topologies.get(url);
}

/** The polygon of a (Multi)Polygon feature with the largest spherical area. */
function largestPart(f) {
  const g = f.geometry;
  if (!g || g.type !== "MultiPolygon") return f;
  let best = null;
  let bestArea = -1;
  for (const coordinates of g.coordinates) {
    const part = { type: "Feature", properties: {}, geometry: { type: "Polygon", coordinates } };
    const a = geoArea(part);
    if (a > bestArea) {
      bestArea = a;
      best = part;
    }
  }
  return best ?? f;
}

/** Object to fit the Country_Page projection to: the country's main polygon,
 * widened to at least `minSpan` degrees so neighbors stay visible. */
function countryFitTarget(focusFeature, points, minSpan) {
  let bounds = null;
  if (focusFeature) {
    bounds = geoBounds(largestPart(focusFeature));
  } else if (points.length > 0) {
    bounds = geoBounds({ type: "MultiPoint", coordinates: points });
  }
  if (!bounds) return { type: "Sphere" };
  let [[x0, y0], [x1, y1]] = bounds;
  if (x1 < x0) x1 += 360; // crosses the antimeridian
  const cx = (x0 + x1) / 2;
  const cy = (y0 + y1) / 2;
  const hw = Math.max((x1 - x0) / 2, minSpan / 2);
  const hh = Math.max((y1 - y0) / 2, minSpan / 4);
  return {
    type: "MultiPoint",
    coordinates: [
      [cx - hw, Math.max(cy - hh, -89)],
      [cx + hw, Math.min(cy + hh, 89)],
    ],
  };
}

/**
 * Projects a world-atlas TopoJSON file.
 *
 * @param {string} optsJson JSON `{ url, width, height, mode: "world"|"country",
 *   focus: ISO numeric id or null, points: [[lon, lat], ...] }`
 * @returns {Promise<string>} JSON `{ countries: [{ id, d, area, cx, cy }],
 *   points: [[x, y] | null] }` in SVG user units (`0..width`, `0..height`).
 */
async function geometry(optsJson) {
  const opts = JSON.parse(optsJson);
  const { url, width, height, mode } = opts;
  const points = Array.isArray(opts.points) ? opts.points : [];
  const validPoints = points.filter((p) => Array.isArray(p));
  const topology = await loadTopology(url);
  const all = feature(topology, topology.objects.countries).features;
  const land = all.filter((f) => String(f.id ?? "") !== ANTARCTICA);

  const projection = geoNaturalEarth1();
  if (mode === "country") {
    const focus = land.find((f) => String(f.id ?? "") === String(opts.focus ?? "")) ?? null;
    const pad = Math.round(Math.min(width, height) * 0.12);
    projection.fitExtent(
      [
        [pad, pad],
        [width - pad, height - pad],
      ],
      countryFitTarget(focus, validPoints, 8),
    );
    projection.clipExtent([
      [0, 0],
      [width, height],
    ]);
  } else {
    projection.fitSize([width, height], { type: "FeatureCollection", features: land });
  }
  const path = geoPath(projection).digits(1);

  const countries = [];
  for (const f of land) {
    const d = path(f);
    if (!d) continue; // clipped away entirely
    const [cx, cy] = path.centroid(largestPart(f));
    countries.push({
      id: String(f.id ?? ""),
      d,
      area: path.area(f),
      cx: Number.isFinite(cx) ? cx : null,
      cy: Number.isFinite(cy) ? cy : null,
    });
  }
  const projected = points.map((p) => {
    if (!Array.isArray(p)) return null;
    const xy = projection(p);
    return xy && Number.isFinite(xy[0]) && Number.isFinite(xy[1]) ? xy : null;
  });
  return JSON.stringify({ countries, points: projected });
}

/**
 * Attaches d3-zoom to `svg`: drag and touch pan, pinch zoom, and
 * Ctrl/Cmd + wheel (or trackpad pinch) zoom. Plain wheel scrolls the page.
 * Calls `onTransform(k, x, y)` after every change.
 */
function attachZoom(svg, layer, onTransform, width, height) {
  const behavior = zoom()
    .scaleExtent([1, 12])
    .translateExtent([
      [0, 0],
      [width, height],
    ])
    .filter((event) => {
      if (event.type === "wheel") return event.ctrlKey || event.metaKey;
      return !event.button;
    })
    .on("zoom", (event) => {
      const t = event.transform;
      layer.setAttribute("transform", t.toString());
      onTransform(t.k, t.x, t.y);
    });
  select(svg).call(behavior);
  zooms.set(svg, behavior);
}

/** Zooms by `factor` around the SVG center (zoom buttons). */
function zoomBy(svg, factor) {
  const behavior = zooms.get(svg);
  if (behavior) select(svg).call(behavior.scaleBy, factor);
}

/** Restores the initial view. */
function resetZoom(svg) {
  const behavior = zooms.get(svg);
  if (behavior) select(svg).call(behavior.transform, zoomIdentity);
}

/** SVG user units per CSS pixel, so tooltips keep a readable size. */
function unitScale(svg, width) {
  const rendered = svg.getBoundingClientRect().width;
  return rendered > 0 ? width / rendered : 1;
}

/**
 * Projects routes for the RouteMap island over a world-atlas base map.
 *
 * @param {string} optsJson JSON `{ url, width, height, minSpan,
 *   routes: [GeoJSON FeatureCollection from atlas_core::geo::route_to_geojson] }`
 * @returns {Promise<string>} JSON `{ countries: [{ id, d, area, cx, cy }],
 *   routes: [{ line: string | null, stations: [[x, y] | null] }] }`, one
 *   `routes` entry per input collection; `stations` follow the collection's
 *   Point features in order. The view fits every station of every route,
 *   including stations outside the page's country (Req 7.5).
 */
async function routeGeometry(optsJson) {
  const opts = JSON.parse(optsJson);
  const { url, width, height } = opts;
  const collections = Array.isArray(opts.routes) ? opts.routes : [];
  const minSpan = Number.isFinite(opts.minSpan) ? opts.minSpan : 3;
  const topology = await loadTopology(url);
  const land = feature(topology, topology.objects.countries).features.filter(
    (f) => String(f.id ?? "") !== ANTARCTICA,
  );

  const coords = [];
  for (const fc of collections) {
    for (const f of fc.features ?? []) {
      if (f.geometry?.type === "Point") coords.push(f.geometry.coordinates);
    }
  }
  const projection = geoNaturalEarth1();
  const pad = Math.round(Math.min(width, height) * 0.1);
  projection.fitExtent(
    [
      [pad, pad],
      [width - pad, height - pad],
    ],
    countryFitTarget(null, coords, minSpan),
  );
  projection.clipExtent([
    [0, 0],
    [width, height],
  ]);
  const path = geoPath(projection).digits(1);

  const countries = [];
  for (const f of land) {
    const d = path(f);
    if (!d) continue;
    const [cx, cy] = path.centroid(largestPart(f));
    countries.push({
      id: String(f.id ?? ""),
      d,
      area: path.area(f),
      cx: Number.isFinite(cx) ? cx : null,
      cy: Number.isFinite(cy) ? cy : null,
    });
  }
  const routes = collections.map((fc) => {
    const features = fc.features ?? [];
    const lineFeature = features.find((f) => f.geometry?.type === "LineString");
    // Straight segments between stations, not great-circle arcs.
    const line = lineFeature
      ? lineFeature.geometry.coordinates
          .map((p) => projection(p))
          .filter((xy) => xy && Number.isFinite(xy[0]) && Number.isFinite(xy[1]))
          .map((xy, i) => `${i === 0 ? "M" : "L"}${xy[0].toFixed(1)},${xy[1].toFixed(1)}`)
          .join("")
      : "";
    const stations = features
      .filter((f) => f.geometry?.type === "Point")
      .map((f) => {
        const xy = projection(f.geometry.coordinates);
        return xy && Number.isFinite(xy[0]) && Number.isFinite(xy[1]) ? xy : null;
      });
    return { line: line || null, stations };
  });
  return JSON.stringify({ countries, routes });
}

globalThis.TrainAtlasMap = Object.freeze({ geometry, routeGeometry, attachZoom, zoomBy, resetZoom, unitScale });
