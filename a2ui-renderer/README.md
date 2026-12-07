# A2UI renderer (`ui://train-atlas/renderer`)

A self-contained HTML bundle that the MCP server (`crates/mcp`) serves as the
`ui://train-atlas/renderer` resource with media type `text/html;profile=mcp-app`.
MCP Apps hosts (ChatGPT, Claude, MCP Inspector, …) load it in a sandboxed
iframe and it renders our `application/a2ui+json` tool payloads as cards.

```
npm install
npm run build      # writes dist/index.html (committed; embedded by the MCP Lambda)
npm run typecheck
npm test           # Vitest + jsdom (tests live in test/, task 10.2)
```

`make build-renderer` at the repo root runs the same build.

## Why a custom renderer instead of `@a2ui/lit`

The official A2UI web renderer (`@a2ui/lit` + `@a2ui/web_core`) consumes the
A2UI v0.9/v1.0 *message stream* (`createSurface`, `updateComponents` with a
flat, id-linked component list, `updateDataModel`, data bindings). Our Rust
Core_Crate emits a simpler data-only tree, `A2uiPayload { root: A2uiNode {
component, props, children } }`, over a fixed domain catalog (TrainCard,
CountrySummary, DealBadge, RouteList, ProjectCard, PriceCell, Text). Using the
official package would need a translation layer plus custom Lit catalog
components, and would pull Lit, the web core, and a Markdown renderer into
the bundle. So this bundle implements the same architecture in about 19 KiB
of plain TypeScript, with no runtime dependencies:

- `<a2ui-surface>` custom element (`src/surface.ts`), light DOM.
- `MessageProcessor` (`src/processor.ts`): extracts payloads from host input,
  renders them with the catalog, and keeps a view stack (an action result
  pushes a view and a Back button appears).
- Catalog components (`src/catalog.ts`). Prop names match
  `crates/core/src/a2ui.rs` exactly.

## Payload input

`src/extract.ts` accepts, in order:

1. `CallToolResult.content[]` items of `type: "resource"` whose
   `resource.mimeType` is `application/a2ui+json` and whose `resource.text`
   is the payload JSON (the pattern in the A2UI MCP Apps guide);
2. `CallToolResult.structuredContent`, holding the payload (`{ root }`) or
   `{ a2ui: payload }`. ChatGPT's `window.openai.toolOutput` is this value;
3. `CallToolResult._meta.a2ui`.

The MCP server should return the payload both as an embedded resource and
in `structuredContent` so both host bridges get it. A result with
`isError: true` shows its text as an error message.

## Host bridges

- **MCP Apps** (SEP-1865, JSON-RPC 2.0 over `postMessage` to `window.parent`):
  sends `ui/initialize` (`protocolVersion: "2026-01-26"`, `appInfo`,
  `appCapabilities`), then `ui/notifications/initialized`; handles
  `ui/notifications/tool-result`, `ui/notifications/host-context-changed`
  (theme), `ping`, and `ui/resource-teardown`; sends `tools/call` for card
  actions, `ui/open-link` for external links when the host advertises
  `openLinks`, and `ui/notifications/size-changed` from a ResizeObserver.
  Incoming messages are accepted only when `event.source === window.parent`.
- **ChatGPT Apps SDK (`window.openai`)**: reads `toolOutput`, listens for
  `openai:set_globals`, uses `callTool` for actions when the MCP Apps
  handshake did not report `serverTools`, and uses `openExternal` for links.

## Safety

- All text is set with `textContent`; the bundle never uses `innerHTML`.
- Links are emitted only for absolute `https:` URLs, with `target="_blank"`
  and `rel="noopener noreferrer"`.
- Actions are data descriptors `{ tool, arguments }`; the tool name must
  match `^[A-Za-z0-9_.-]{1,64}$`.
- Unknown components are skipped (with a console warning) and their
  children are rendered in their place. Nesting deeper than 32 is dropped.
- Deal and Availability_Status show a text label and an aria-hidden symbol
  as well as a color.
- No network fetches, no external assets, system fonts only.
