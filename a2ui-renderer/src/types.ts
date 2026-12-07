// Wire format produced by the Rust Core_Crate (`crates/core/src/schema.rs`,
// `crates/core/src/a2ui.rs`): `A2uiPayload { root: A2uiNode }`, served as
// `application/a2ui+json`.

export const A2UI_MEDIA_TYPE = "application/a2ui+json";

/** The A2UI_Catalog. Names match the serde (PascalCase) variant names. */
export const CATALOG = [
  "TrainCard",
  "CountrySummary",
  "DealBadge",
  "RouteList",
  "ProjectCard",
  "PriceCell",
  "Text",
] as const;

export type ComponentName = (typeof CATALOG)[number];

export type Json = null | boolean | number | string | Json[] | { [k: string]: Json };
export type Props = { [k: string]: Json };

export interface A2uiNode {
  component: string;
  props?: Props;
  children?: A2uiNode[];
}

export interface A2uiPayload {
  root: A2uiNode;
}

/** Data-only action descriptor carried by TrainCard and deal PriceCell props. */
export interface ToolAction {
  tool: string;
  arguments: { [k: string]: Json };
}

export function isCatalogComponent(name: unknown): name is ComponentName {
  return typeof name === "string" && (CATALOG as readonly string[]).includes(name);
}
