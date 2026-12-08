// The single place that maps timetable types and train names to the catalog
// train pages (`/train/{slug}`) built by the static site. If a slug is not
// published, delete its entry here and nothing else needs to change.
// Slugs as agreed with the catalog author; verify them against crates/site.

/** Type code (URL slug, see types.ts) to catalog pages, in display order. */
export const TYPE_ABOUT: Readonly<Record<string, readonly string[]>> = {
  raj: ["rajdhani-express"],
  shtb: ["shatabdi-express"],
  drnt: ["duronto-express"],
  gr: ["garib-rath"],
  jshtb: ["jan-shatabdi"],
  skr: ["sampark-kranti-express"],
  toy: ["darjeeling-himalayan-railway", "kalka-shimla-railway", "nilgiri-mountain-railway", "matheran-hill-railway"],
};

/** Link text for pages that list several services (the hill railways). */
export const SLUG_LABEL: Readonly<Record<string, string>> = {
  "darjeeling-himalayan-railway": "Darjeeling Himalayan Railway",
  "kalka-shimla-railway": "Kalka–Shimla Railway",
  "nilgiri-mountain-railway": "Nilgiri Mountain Railway",
  "matheran-hill-railway": "Matheran Hill Railway",
};

/** Premium brands recognised in a train name. The first match wins, so Jan Shatabdi precedes Shatabdi. */
export const BRAND_PATTERNS: readonly (readonly [RegExp, string])[] = [
  [/\bjan[\s-]*shatabdi\b/i, "jan-shatabdi"],
  [/\bshatabdi\b/i, "shatabdi-express"],
  [/\brajdhani\b/i, "rajdhani-express"],
  [/\bduronto\b/i, "duronto-express"],
  [/\bgarib[\s-]*rath\b/i, "garib-rath"],
  [/\bhumsafar\b/i, "humsafar-express"],
  [/\btejas\b/i, "tejas-express"],
  [/\bsampark\s+kranti\b|\bs\.?\s+kranti\b/i, "sampark-kranti-express"],
  [/\bvande[\s-]*bharat\b/i, "vande-bharat"],
  [/\bgatimaan\b/i, "gatimaan-express"],
];

/** Catalog slug for a premium train name, or null. */
export function brandSlug(name: string | null | undefined): string | null {
  const n = name ?? "";
  for (const [re, slug] of BRAND_PATTERNS) if (re.test(n)) return slug;
  return null;
}

/** Catalog slugs for a type page (URL slug of the type), possibly none. */
export const aboutForType = (typeSlug: string): readonly string[] => TYPE_ABOUT[typeSlug] ?? [];
