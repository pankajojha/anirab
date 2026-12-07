// Finds A2UI payloads in whatever the host hands us:
//
// - an `A2uiPayload` object (`{ root }`) or its JSON text;
// - `{ a2ui: A2uiPayload }`;
// - an MCP `CallToolResult` (as delivered by `ui/notifications/tool-result`
//   or returned from `tools/call`): embedded `resource` content items with
//   mimeType `application/a2ui+json`, then `structuredContent`, then
//   `_meta["a2ui"]`;
// - ChatGPT's `window.openai.toolOutput` (the tool's `structuredContent`).

import { A2UI_MEDIA_TYPE, type A2uiPayload } from "./types";

const MAX_DEPTH = 6;

function isRecord(v: unknown): v is Record<string, unknown> {
  return v !== null && typeof v === "object" && !Array.isArray(v);
}

function isPayload(v: unknown): v is A2uiPayload {
  return isRecord(v) && isRecord(v.root) && typeof v.root.component === "string";
}

function parse(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}

function isA2uiMime(m: unknown): boolean {
  return typeof m === "string" && (m.split(";")[0].trim() === A2UI_MEDIA_TYPE || m === "application/json+a2ui");
}

function collect(v: unknown, out: A2uiPayload[], depth: number): void {
  if (depth > MAX_DEPTH || v === null || v === undefined) return;
  if (typeof v === "string") {
    collect(parse(v), out, depth + 1);
    return;
  }
  if (Array.isArray(v)) {
    for (const x of v) collect(x, out, depth + 1);
    return;
  }
  if (!isRecord(v)) return;
  if (isPayload(v)) {
    out.push(v);
    return;
  }
  if ("a2ui" in v) {
    collect(v.a2ui, out, depth + 1);
    return;
  }
  const before = out.length;
  if (Array.isArray(v.content)) {
    for (const item of v.content) {
      if (!isRecord(item)) continue;
      const res = isRecord(item.resource) ? item.resource : undefined;
      if (item.type === "resource" && res && isA2uiMime(res.mimeType) && typeof res.text === "string") {
        collect(res.text, out, depth + 1);
      }
    }
  }
  if (out.length === before && "structuredContent" in v) collect(v.structuredContent, out, depth + 1);
  if (out.length === before && isRecord(v._meta) && "a2ui" in v._meta) collect(v._meta.a2ui, out, depth + 1);
}

/** Every A2UI payload found in `input`, in order. */
export function extractPayloads(input: unknown): A2uiPayload[] {
  const out: A2uiPayload[] = [];
  collect(input, out, 0);
  return out;
}

/** True when `input` is a CallToolResult flagged as an error. */
export function toolErrorText(input: unknown): string | null {
  if (!isRecord(input) || input.isError !== true) return null;
  const texts = Array.isArray(input.content)
    ? input.content.filter((c): c is { text: string } => isRecord(c) && c.type === "text" && typeof c.text === "string").map((c) => c.text)
    : [];
  return texts.join(" ") || "The tool returned an error.";
}
