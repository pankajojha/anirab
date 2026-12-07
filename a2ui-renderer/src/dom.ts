// DOM helpers. All text goes through `textContent`; nothing in this bundle
// assigns `innerHTML`, so a payload can never inject markup (Req 15.2).

import type { Json, Props } from "./types";

export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className?: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (className) e.className = className;
  if (text !== undefined) e.textContent = text;
  return e;
}

/** A string prop; numbers are stringified, anything else is "". */
export function str(props: Props, key: string): string {
  const v = props[key];
  if (typeof v === "string") return v;
  if (typeof v === "number" && Number.isFinite(v)) return String(v);
  return "";
}

export function num(props: Props, key: string): number | undefined {
  const v = props[key];
  return typeof v === "number" && Number.isFinite(v) ? v : undefined;
}

export function bool(props: Props, key: string): boolean {
  return props[key] === true;
}

export function obj(v: Json | undefined): Props | undefined {
  return v !== null && typeof v === "object" && !Array.isArray(v) ? v : undefined;
}

export function arr(v: Json | undefined): Json[] {
  return Array.isArray(v) ? v : [];
}

export function strings(v: Json | undefined): string[] {
  return arr(v).filter((x): x is string => typeof x === "string");
}

/** `url` normalized when it is an absolute `https:` URL, else `null` (Req 5.4). */
export function safeHttpsUrl(url: unknown): string | null {
  if (typeof url !== "string" || url.length === 0) return null;
  try {
    const u = new URL(url);
    return u.protocol === "https:" ? u.href : null;
  } catch {
    return null;
  }
}

/** Human-readable timestamp; falls back to the raw string. */
export function formatTimestamp(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  try {
    return d.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short", timeZone: "UTC" }) + " UTC";
  } catch {
    return d.toISOString();
  }
}

/** Label + value row, skipped when the value is empty. */
export function fact(parent: HTMLElement, label: string, value: string): void {
  if (!value) return;
  const row = el("div", "fact");
  row.append(el("dt", undefined, label), el("dd", undefined, value));
  parent.append(row);
}
