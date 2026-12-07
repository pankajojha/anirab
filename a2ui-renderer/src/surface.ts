// `<a2ui-surface>`: the mount point the MessageProcessor renders into.
// Light DOM (no shadow root) so the inlined stylesheet applies and tests can
// query rendered nodes directly.

import { el } from "./dom";
import type { SurfaceLike } from "./processor";
import { waitingFragment } from "./processor";

export class A2uiSurface extends HTMLElement implements SurfaceLike {
  private statusEl: HTMLElement | null = null;
  private contentEl: HTMLElement | null = null;
  private navEl: HTMLElement | null = null;

  connectedCallback(): void {
    if (this.contentEl) return;
    this.navEl = el("nav", "surface__nav");
    this.navEl.hidden = true;
    this.statusEl = el("p", "surface__status");
    this.statusEl.setAttribute("role", "status");
    this.statusEl.setAttribute("aria-live", "polite");
    this.statusEl.hidden = true;
    this.contentEl = el("div", "surface__content");
    this.contentEl.append(waitingFragment());
    this.append(this.navEl, this.statusEl, this.contentEl);
  }

  show(content: DocumentFragment, opts: { canGoBack: boolean; onBack: () => void }): void {
    this.connectedCallback();
    this.navEl!.replaceChildren();
    this.navEl!.hidden = !opts.canGoBack;
    if (opts.canGoBack) {
      const back = el("button", "action action--back", "← Back");
      back.type = "button";
      back.addEventListener("click", opts.onBack);
      this.navEl!.append(back);
    }
    this.statusEl!.hidden = true;
    this.statusEl!.textContent = "";
    this.contentEl!.replaceChildren(content);
  }

  showStatus(text: string, kind: "info" | "error"): void {
    this.connectedCallback();
    this.statusEl!.textContent = text;
    this.statusEl!.dataset.kind = kind;
    this.statusEl!.hidden = false;
  }
}

export function defineSurface(): void {
  if (!customElements.get("a2ui-surface")) customElements.define("a2ui-surface", A2uiSurface);
}
