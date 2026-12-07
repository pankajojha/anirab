// MessageProcessor: turns `application/a2ui+json` payloads into DOM using
// the A2UI_Catalog and hands the result to the attached `<a2ui-surface>`.
//
// Unknown components are skipped (Req 15.5): the node itself is not
// rendered, a warning is recorded, and its children are rendered in its
// place so the remaining catalog components still show.

import { COMPONENTS, type RenderContext } from "./catalog";
import { el } from "./dom";
import { extractPayloads, toolErrorText } from "./extract";
import { isCatalogComponent, type A2uiNode, type A2uiPayload, type Props, type ToolAction } from "./types";

/** Nesting limit; deeper nodes are dropped. */
export const MAX_NODE_DEPTH = 32;

export interface RenderResult {
  fragment: DocumentFragment;
  /** Names of skipped (non-catalog) components, in document order. */
  skipped: string[];
}

function propsOf(n: A2uiNode): Props {
  const p = n.props;
  return p !== null && typeof p === "object" && !Array.isArray(p) ? p : {};
}

/** Render one payload to a fragment. Pure apart from DOM creation. */
export function renderPayload(payload: A2uiPayload, ctx: RenderContext): RenderResult {
  const skipped: string[] = [];
  const fragment = document.createDocumentFragment();

  const renderInto = (parent: Node, node: unknown, depth: number): void => {
    if (depth > MAX_NODE_DEPTH || node === null || typeof node !== "object") return;
    const n = node as A2uiNode;
    const children = Array.isArray(n.children) ? n.children : [];
    if (!isCatalogComponent(n.component)) {
      skipped.push(typeof n.component === "string" ? n.component : String(n.component));
      for (const c of children) renderInto(parent, c, depth + 1);
      return;
    }
    let rendered;
    try {
      rendered = COMPONENTS[n.component](propsOf(n), ctx);
    } catch {
      skipped.push(n.component);
      for (const c of children) renderInto(parent, c, depth + 1);
      return;
    }
    rendered.el.dataset.component = n.component;
    parent.appendChild(rendered.el);
    const target = rendered.slot ?? parent;
    for (const c of children) renderInto(target, c, depth + 1);
    if (rendered.slot && rendered.slot.childElementCount === 0) rendered.slot.remove();
  };

  renderInto(fragment, payload.root, 0);
  return { fragment, skipped };
}

/** The element interface MessageProcessor drives (implemented by `<a2ui-surface>`). */
export interface SurfaceLike {
  show(content: DocumentFragment, opts: { canGoBack: boolean; onBack: () => void }): void;
  showStatus(text: string, kind: "info" | "error"): void;
}

export interface ProcessorOptions {
  /** Executes a card action; resolves with the raw tool result. */
  callTool(name: string, args: Record<string, unknown>): Promise<unknown>;
  openLink?(url: string): boolean;
  onWarning?(message: string): void;
}

/**
 * Holds the attached surface and a view stack: tool results from the host
 * replace the stack; results of card actions push onto it so the user can
 * go back.
 */
export class MessageProcessor {
  private surface: SurfaceLike | null = null;
  private stack: A2uiPayload[] = [];
  private readonly ctx: RenderContext;

  constructor(private readonly opts: ProcessorOptions) {
    this.ctx = {
      onAction: (a) => void this.runAction(a),
      openLink: opts.openLink,
    };
  }

  attach(surface: SurfaceLike): void {
    this.surface = surface;
    this.redraw();
  }

  /** Feed host input (payload, JSON text, or CallToolResult). Returns true if something rendered. */
  processMessages(input: unknown, mode: "replace" | "push" = "replace"): boolean {
    const err = toolErrorText(input);
    if (err) {
      this.surface?.showStatus(err, "error");
      return false;
    }
    const payloads = extractPayloads(input);
    const latest = payloads[payloads.length - 1];
    if (!latest) return false;
    if (mode === "replace") this.stack = [latest];
    else this.stack.push(latest);
    this.redraw();
    return true;
  }

  back(): void {
    if (this.stack.length > 1) {
      this.stack.pop();
      this.redraw();
    }
  }

  get depth(): number {
    return this.stack.length;
  }

  private redraw(): void {
    const top = this.stack[this.stack.length - 1];
    if (!this.surface || !top) return;
    const { fragment, skipped } = renderPayload(top, this.ctx);
    for (const name of skipped) this.opts.onWarning?.(`Skipped unknown A2UI component "${name}"`);
    this.surface.show(fragment, { canGoBack: this.stack.length > 1, onBack: () => this.back() });
  }

  private async runAction(action: ToolAction): Promise<void> {
    this.surface?.showStatus("Loading…", "info");
    try {
      const result = await this.opts.callTool(action.tool, action.arguments);
      if (!this.processMessages(result, "push")) {
        if (!toolErrorText(result)) this.surface?.showStatus("No displayable result.", "error");
      }
    } catch (e) {
      this.surface?.showStatus(e instanceof Error ? e.message : "The tool call failed.", "error");
    }
  }
}

/** Placeholder content shown before any result arrives. */
export function waitingFragment(): DocumentFragment {
  const f = document.createDocumentFragment();
  f.append(el("p", "muted", "Waiting for train results…"));
  return f;
}
