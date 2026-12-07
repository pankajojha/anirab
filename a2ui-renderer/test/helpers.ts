import country from "./fixtures/country-fr.json";
import deals from "./fixtures/deals.json";
import projects from "./fixtures/projects.json";
import trainDetail from "./fixtures/train-tgv.json";
import trains from "./fixtures/trains.json";
import trainsNoPrices from "./fixtures/trains-no-prices.json";
import type { RenderContext } from "../src/catalog";
import { renderPayload } from "../src/processor";
import type { A2uiPayload, ToolAction } from "../src/types";

/** Payloads produced by `crates/core/examples/a2ui_fixtures.rs`. */
export const FIXTURES = {
  trains: trains as unknown as A2uiPayload,
  trainsNoPrices: trainsNoPrices as unknown as A2uiPayload,
  country: country as unknown as A2uiPayload,
  trainDetail: trainDetail as unknown as A2uiPayload,
  deals: deals as unknown as A2uiPayload,
  projects: projects as unknown as A2uiPayload,
};

export const INDICATIVE = "Prices are indicative. The final fare is set on the operator website.";

/** Render a payload into a fresh container attached to the document. */
export function render(payload: unknown, actions: ToolAction[] = []): { root: HTMLElement; skipped: string[] } {
  const ctx: RenderContext = { onAction: (a) => actions.push(a) };
  const { fragment, skipped } = renderPayload(payload as A2uiPayload, ctx);
  const root = document.createElement("div");
  root.append(fragment);
  document.body.append(root);
  return { root, skipped };
}

export function components(root: ParentNode): string[] {
  return [...root.querySelectorAll<HTMLElement>("[data-component]")].map((e) => e.dataset.component!);
}
