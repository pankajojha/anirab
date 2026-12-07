// Entry point of the ui://train-atlas/renderer MCP App.

import { HostBridge } from "./bridge";
import { MessageProcessor } from "./processor";
import { defineSurface, type A2uiSurface } from "./surface";

export function start(win: Window = window): { processor: MessageProcessor; bridge: HostBridge } {
  defineSurface();
  const doc = win.document;
  let surface = doc.querySelector<A2uiSurface>("a2ui-surface");
  if (!surface) {
    surface = doc.createElement("a2ui-surface") as A2uiSurface;
    doc.body.append(surface);
  }

  let bridge: HostBridge;
  const processor = new MessageProcessor({
    callTool: (name, args) => bridge.callTool(name, args),
    openLink: (url) => bridge.openLink(url),
    onWarning: (m) => console.warn(m),
  });
  bridge = new HostBridge(win, {
    onToolResult: (r) => processor.processMessages(r, "replace"),
    onTheme: (t) => {
      doc.documentElement.dataset.theme = t;
    },
  });
  processor.attach(surface);

  if (typeof ResizeObserver !== "undefined") {
    let last = "";
    new ResizeObserver(() => {
      const w = Math.ceil(doc.documentElement.scrollWidth);
      const h = Math.ceil(doc.documentElement.scrollHeight);
      const key = `${w}x${h}`;
      if (key !== last) {
        last = key;
        bridge.sizeChanged(w, h);
      }
    }).observe(doc.body);
  }

  void bridge.connect();
  return { processor, bridge };
}

if (typeof window !== "undefined" && !(window as unknown as { __A2UI_NO_AUTOSTART__?: boolean }).__A2UI_NO_AUTOSTART__) {
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", () => start());
  else start();
}
