// Builds a valid PriceDataset (crates/core/src/schema.rs `PriceDataset`,
// schema_version 1) from the curated fare file, stamped with `now` so no
// price is a Stale_Price. Used by server.mjs to serve `/data/prices.json`.
//
// Deterministic variations so the e2e tests have something to assert on:
// - the first record is a promotion Deal, the second a price-drop Deal (25%);
// - availability cycles through available / limited / sold_out / unknown.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const CURATED = path.resolve(here, "../../data/curated-prices.json");
const AVAILABILITY = ["available", "limited", "sold_out", "unknown"];

/** @param {Date} now */
export function buildPriceDataset(now = new Date()) {
  const curated = JSON.parse(fs.readFileSync(CURATED, "utf8"));
  const retrievedAt = new Date(now.getTime() - 60 * 60 * 1000).toISOString();
  const records = curated.map((c, i) => {
    const rec = {
      route_id: c.route_id,
      service_class_id: c.service_class_id,
      currency: c.currency,
      min: c.min,
      ...(c.max != null ? { max: c.max } : {}),
      availability: AVAILABILITY[i % AVAILABILITY.length],
      promotion: i === 0,
      provider_id: "curated",
      retrieved_at: retrievedAt,
      is_deal: false,
    };
    if (i === 0) {
      rec.is_deal = true;
      rec.deal_reason = "promotion";
    } else if (i === 1) {
      rec.is_deal = true;
      rec.deal_reason = "price_drop";
      rec.median_min_30d = Math.round(c.min / 0.75);
      rec.savings_pct = 25;
    }
    return rec;
  });
  return {
    schema_version: 1,
    generated_at: now.toISOString(),
    deal_threshold_pct: 15,
    records,
  };
}
