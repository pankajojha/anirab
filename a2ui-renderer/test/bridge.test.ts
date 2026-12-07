// Req 15.4: a card action calls the MCP tool through the host and renders
// the returned payload. Covers the MCP Apps postMessage bridge and the
// ChatGPT `window.openai` bridge, driven through `start()`.

import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { A2UI_MEDIA_TYPE } from "../src/types";
import { FIXTURES } from "./helpers";

type Start = typeof import("../src/main").start;
let start: Start;

beforeAll(async () => {
  (window as unknown as { __A2UI_NO_AUTOSTART__: boolean }).__A2UI_NO_AUTOSTART__ = true;
  ({ start } = await import("../src/main"));
});

afterEach(() => {
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

/** A stand-in for the sandboxed app frame: its own event target, sharing the test document. */
function appWindow(extra: Record<string, unknown> = {}): Window {
  return Object.assign(new EventTarget(), { document, ...extra }) as unknown as Window;
}

const flush = () => new Promise((r) => setTimeout(r, 0));

async function until(cond: () => boolean): Promise<void> {
  for (let i = 0; i < 50 && !cond(); i++) await flush();
  expect(cond()).toBe(true);
}

const surface = () => document.querySelector("a2ui-surface")!;
const trainTitles = () => [...surface().querySelectorAll(".card__title")].map((e) => e.textContent);

describe("MCP Apps bridge (postMessage JSON-RPC)", () => {
  it("handshakes, renders host tool results, and runs card actions via tools/call", async () => {
    const app = appWindow({ parent: window });
    const sent: Record<string, unknown>[] = [];
    const reply = (data: unknown) =>
      setTimeout(() => app.dispatchEvent(new MessageEvent("message", { data, source: window })), 0);

    vi.spyOn(window, "postMessage").mockImplementation((msg: unknown) => {
      const m = msg as { id?: number; method: string; params?: unknown };
      sent.push(m);
      if (m.method === "ui/initialize") {
        reply({ jsonrpc: "2.0", id: m.id, result: { hostCapabilities: { serverTools: {} }, hostContext: { theme: "dark" } } });
      } else if (m.method === "tools/call") {
        reply({
          jsonrpc: "2.0",
          id: m.id,
          result: {
            content: [
              { type: "text", text: "TGV inOui" },
              { type: "resource", resource: { uri: "a2ui://get_train", mimeType: A2UI_MEDIA_TYPE, text: JSON.stringify(FIXTURES.trainDetail) } },
            ],
          },
        });
      }
    });

    start(app);
    await until(() => sent.some((m) => m.method === "ui/notifications/initialized"));
    expect(sent[0]).toMatchObject({ jsonrpc: "2.0", method: "ui/initialize" });
    expect(document.documentElement.dataset.theme).toBe("dark");

    // Host pushes the initial tool result.
    app.dispatchEvent(
      new MessageEvent("message", {
        data: { jsonrpc: "2.0", method: "ui/notifications/tool-result", params: { content: [], structuredContent: FIXTURES.trains } },
        source: window,
      }),
    );
    expect(trainTitles()).toEqual(["TGV inOui", "ICE 3"]);

    // Messages from anything other than the parent are ignored.
    app.dispatchEvent(
      new MessageEvent("message", {
        data: { jsonrpc: "2.0", method: "ui/notifications/tool-result", params: { structuredContent: FIXTURES.projects } },
      }),
    );
    expect(trainTitles()).toEqual(["TGV inOui", "ICE 3"]);

    surface().querySelector<HTMLButtonElement>('[data-component="TrainCard"] button.action')!.click();
    await until(() => surface().querySelector('[data-component="RouteList"]') !== null);

    const call = sent.find((m) => m.method === "tools/call");
    expect(call).toMatchObject({ jsonrpc: "2.0", method: "tools/call", params: { name: "get_train", arguments: { slug: "tgv" } } });
    expect(surface().textContent).toContain("Paris Est");

    // The action result was pushed: Back returns to the list.
    const back = surface().querySelector<HTMLButtonElement>(".action--back")!;
    expect(back).not.toBeNull();
    back.click();
    expect(trainTitles()).toEqual(["TGV inOui", "ICE 3"]);
  });

  it("shows tool errors from tools/call as status text", async () => {
    const app = appWindow({ parent: window });
    vi.spyOn(window, "postMessage").mockImplementation((msg: unknown) => {
      const m = msg as { id?: number; method: string };
      const result =
        m.method === "ui/initialize"
          ? { hostCapabilities: { serverTools: {} } }
          : m.method === "tools/call"
            ? { isError: true, content: [{ type: "text", text: "unknown train slug `nope`" }] }
            : undefined;
      if (result) setTimeout(() => app.dispatchEvent(new MessageEvent("message", { data: { jsonrpc: "2.0", id: m.id, result }, source: window })), 0);
    });
    const { processor } = start(app);
    await flush();
    await flush();
    processor.processMessages({ root: { component: "TrainCard", props: { name: "X", action: { tool: "get_train", arguments: { slug: "nope" } } } } });
    surface().querySelector<HTMLButtonElement>("button.action")!.click();
    await until(() => surface().querySelector(".surface__status")!.textContent === "unknown train slug `nope`");
    expect(surface().querySelector<HTMLElement>(".surface__status")!.dataset.kind).toBe("error");
  });
});

describe("ChatGPT window.openai bridge", () => {
  it("renders toolOutput and runs card actions through callTool", async () => {
    const callTool = vi.fn(async () => ({ structuredContent: FIXTURES.trainDetail }));
    const app = appWindow({ openai: { toolOutput: FIXTURES.trains, callTool } });

    start(app);
    expect(trainTitles()).toEqual(["TGV inOui", "ICE 3"]);

    surface().querySelectorAll<HTMLButtonElement>('[data-component="TrainCard"] button.action')[1].click();
    expect(callTool).toHaveBeenCalledWith("get_train", { slug: "ice" });
    await until(() => surface().querySelector('[data-component="RouteList"]') !== null);
  });

  it("re-renders on openai:set_globals", () => {
    const app = appWindow({ openai: {} });
    start(app);
    expect(surface().textContent).toContain("Waiting for train results");
    app.dispatchEvent(new CustomEvent("openai:set_globals", { detail: { globals: { toolOutput: FIXTURES.projects } } }));
    expect(surface().querySelector('[data-component="ProjectCard"]')).not.toBeNull();
  });
});
