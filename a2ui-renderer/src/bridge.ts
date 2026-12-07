// Host bridges (Req 15.4).
//
// 1. MCP Apps (SEP-1865, `@modelcontextprotocol/ext-apps` wire protocol):
//    JSON-RPC 2.0 over `window.parent.postMessage`. The View sends
//    `ui/initialize` and then `ui/notifications/initialized`; the host
//    delivers tool results with `ui/notifications/tool-result`; card actions
//    go out as `tools/call`; links as `ui/open-link`; content size as
//    `ui/notifications/size-changed`. Implemented directly (no SDK) to keep
//    the bundle small.
// 2. ChatGPT Apps SDK compatibility (`window.openai`): `toolOutput` plus the
//    `openai:set_globals` event for results, `callTool` for actions, and
//    `openExternal` for links. Used when present and the MCP Apps
//    handshake has not established `serverTools`.

type Id = number;

interface Pending {
  resolve(v: unknown): void;
  reject(e: Error): void;
}

export interface HostEvents {
  onToolResult(result: unknown): void;
  onTheme?(theme: "light" | "dark"): void;
}

interface OpenAiGlobals {
  toolOutput?: unknown;
  theme?: string;
  callTool?: (name: string, args: Record<string, unknown>) => Promise<unknown>;
  openExternal?: (opts: { href: string }) => void;
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return v !== null && typeof v === "object" && !Array.isArray(v);
}

export const APP_INFO = { name: "train-atlas-renderer", version: "0.1.0" };
export const PROTOCOL_VERSION = "2026-01-26";
const REQUEST_TIMEOUT_MS = 30_000;

export class HostBridge {
  private nextId: Id = 1;
  private readonly pending = new Map<Id, Pending>();
  private hostCapabilities: Record<string, unknown> = {};
  private initialized = false;
  private readonly parent: Window | null;

  constructor(
    private readonly win: Window,
    private readonly events: HostEvents,
  ) {
    this.parent = win.parent && win.parent !== win ? win.parent : null;
  }

  private get openai(): OpenAiGlobals | undefined {
    const o = (this.win as unknown as { openai?: OpenAiGlobals }).openai;
    return isRecord(o) ? o : undefined;
  }

  /** Start listening and run the MCP Apps handshake. Resolves once connected (or immediately without a parent). */
  async connect(): Promise<void> {
    this.win.addEventListener("message", (ev) => this.onMessage(ev));
    this.win.addEventListener("openai:set_globals", (ev) => {
      const globals = isRecord((ev as CustomEvent).detail) ? ((ev as CustomEvent).detail as Record<string, unknown>).globals : undefined;
      if (isRecord(globals)) {
        if ("toolOutput" in globals && globals.toolOutput != null) this.events.onToolResult(globals.toolOutput);
        if (globals.theme === "dark" || globals.theme === "light") this.events.onTheme?.(globals.theme);
      }
    });
    const o = this.openai;
    if (o?.toolOutput != null) this.events.onToolResult(o.toolOutput);
    if (o?.theme === "dark" || o?.theme === "light") this.events.onTheme?.(o.theme);

    if (!this.parent) return;
    try {
      const result = await this.request("ui/initialize", {
        protocolVersion: PROTOCOL_VERSION,
        appInfo: APP_INFO,
        appCapabilities: { availableDisplayModes: ["inline"] },
      });
      if (isRecord(result)) {
        if (isRecord(result.hostCapabilities)) this.hostCapabilities = result.hostCapabilities;
        const ctx = isRecord(result.hostContext) ? result.hostContext : undefined;
        if (ctx?.theme === "dark" || ctx?.theme === "light") this.events.onTheme?.(ctx.theme);
      }
      this.initialized = true;
      this.notify("ui/notifications/initialized", {});
    } catch {
      // Not an MCP Apps host (or it did not answer); window.openai may still work.
    }
  }

  /** Call an MCP server tool through the host. */
  callTool(name: string, args: Record<string, unknown>): Promise<unknown> {
    const o = this.openai;
    const mcpApps = this.parent && this.initialized && (!o?.callTool || "serverTools" in this.hostCapabilities);
    if (mcpApps) return this.request("tools/call", { name, arguments: args });
    if (o?.callTool) return o.callTool(name, args);
    if (this.parent && this.initialized) return this.request("tools/call", { name, arguments: args });
    return Promise.reject(new Error("This host does not support tool calls."));
  }

  /** Ask the host to open an https URL. Returns true if a host API took it. */
  openLink(url: string): boolean {
    if (this.parent && this.initialized && "openLinks" in this.hostCapabilities) {
      this.request("ui/open-link", { url }).catch(() => undefined);
      return true;
    }
    const o = this.openai;
    if (o?.openExternal) {
      o.openExternal({ href: url });
      return true;
    }
    return false;
  }

  /** Report content size so the host can size the iframe. */
  sizeChanged(width: number, height: number): void {
    if (this.parent && this.initialized) this.notify("ui/notifications/size-changed", { width, height });
  }

  private post(msg: Record<string, unknown>): void {
    // The sandboxed frame has an opaque origin and the host origin is not
    // known in advance, so "*" is required; incoming messages are checked
    // against `event.source` instead.
    this.parent?.postMessage({ jsonrpc: "2.0", ...msg }, "*");
  }

  private notify(method: string, params: unknown): void {
    this.post({ method, params });
  }

  private request(method: string, params: unknown): Promise<unknown> {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`${method} timed out`));
      }, REQUEST_TIMEOUT_MS);
      this.pending.set(id, {
        resolve: (v) => {
          clearTimeout(timer);
          resolve(v);
        },
        reject: (e) => {
          clearTimeout(timer);
          reject(e);
        },
      });
      this.post({ id, method, params });
    });
  }

  private onMessage(ev: MessageEvent): void {
    if (!this.parent || ev.source !== this.parent) return;
    const msg = ev.data;
    if (!isRecord(msg) || msg.jsonrpc !== "2.0") return;

    // Response to one of our requests.
    if ("id" in msg && !("method" in msg)) {
      const p = this.pending.get(msg.id as Id);
      if (!p) return;
      this.pending.delete(msg.id as Id);
      if (isRecord(msg.error)) p.reject(new Error(typeof msg.error.message === "string" ? msg.error.message : "Host error"));
      else p.resolve(msg.result);
      return;
    }

    const method = msg.method;
    const params = msg.params;
    switch (method) {
      case "ui/notifications/tool-result":
        this.events.onToolResult(params);
        return;
      case "ui/notifications/host-context-changed":
        if (isRecord(params) && (params.theme === "dark" || params.theme === "light")) this.events.onTheme?.(params.theme);
        return;
      case "ping":
      case "ui/resource-teardown":
        if ("id" in msg) this.post({ id: msg.id, result: {} });
        return;
      default:
        // Requests we do not implement (e.g. host → app tools/call) get a JSON-RPC error.
        if ("id" in msg && typeof method === "string") {
          this.post({ id: msg.id, error: { code: -32601, message: `Method not found: ${method}` } });
        }
    }
  }
}
