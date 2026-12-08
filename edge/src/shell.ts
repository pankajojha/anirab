// Page shell: the static site publishes `/shell.html`, a full page whose
// <title> contains `{{TITLE}}` and whose `<main id="main">` holds exactly
// `<!--PAGE-CONTENT-->`. Until that asset exists, a minimal built-in shell is
// used. Scripts are not needed by these pages (CSP forbids inline ones).
import { escapeHtml } from "./html.ts";
import { withHeaders } from "./http.ts";

export const TITLE_MARKER = "{{TITLE}}";
export const CONTENT_MARKER = "<!--PAGE-CONTENT-->";

export const FALLBACK_SHELL = `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{{TITLE}} | World Train Atlas</title>
<link rel="icon" href="/assets/favicon.svg" type="image/svg+xml">
<link rel="stylesheet" href="/assets/tailwind.css">
</head>
<body>
<div class="flex min-h-screen flex-col bg-background text-foreground">
<a href="#main" class="sr-only focus:not-sr-only focus:fixed focus:left-2 focus:top-2 focus:z-50">Skip to main content</a>
<header class="border-b border-border bg-card"><div class="site-container flex items-center justify-between gap-4 py-3">
<a href="/" class="text-lg font-bold tracking-tight">World Train Atlas</a>
<nav aria-label="Main"><ul class="flex items-center gap-1"><li><a href="/" class="block px-3 py-2 text-sm font-medium">Countries</a></li><li><a href="/trains" class="block px-3 py-2 text-sm font-medium">Trains</a></li><li><a href="/deals" class="block px-3 py-2 text-sm font-medium">Deals</a></li><li><a href="/in" class="block px-3 py-2 text-sm font-medium">India timetables</a></li></ul></nav>
</div></header>
<main id="main" class="site-container flex-1 py-6">${CONTENT_MARKER}</main>
<footer class="border-t border-border bg-card"><div class="site-container py-4 text-sm">World Train Atlas. Indian timetable data: datameet, CC0, 2016 snapshot.</div></footer>
</div>
</body>
</html>
`;

let shellCache: Promise<string> | null = null;

async function fetchShell(assets: Fetcher, origin: string): Promise<string> {
  let url = new URL("/shell.html", origin);
  // Static Assets may canonicalize `/shell.html` with a redirect; follow it inside the asset binding.
  for (let hops = 0; hops < 3; hops++) {
    const res = await assets.fetch(new Request(url, { redirect: "manual" }));
    if (res.status >= 300 && res.status < 400 && res.headers.get("Location")) {
      url = new URL(res.headers.get("Location")!, url);
      continue;
    }
    if (!res.ok) break;
    const text = await res.text();
    if (text.includes(TITLE_MARKER) && text.includes(CONTENT_MARKER)) return text;
    break;
  }
  return FALLBACK_SHELL;
}

/** The shell is cached per isolate; a failed lookup is not cached beyond the request. */
export function loadShell(assets: Fetcher, origin: string): Promise<string> {
  shellCache ??= fetchShell(assets, origin).then((s) => {
    if (s === FALLBACK_SHELL) shellCache = null;
    return s;
  }, (err) => {
    shellCache = null;
    throw err;
  });
  return shellCache;
}

/** Fills the markers. Replacer functions keep `$` in titles literal. */
export function fillShell(shell: string, title: string, body: string): string {
  return shell.replaceAll(TITLE_MARKER, () => escapeHtml(title)).replace(CONTENT_MARKER, () => body);
}

export async function renderPage(
  assets: Fetcher,
  request: Request,
  page: { title: string; body: string; status?: number },
): Promise<Response> {
  let shell: string;
  try {
    shell = await loadShell(assets, new URL(request.url).origin);
  } catch {
    shell = FALLBACK_SHELL;
  }
  const status = page.status ?? 200;
  return withHeaders(new Response(fillShell(shell, page.title, page.body), { status }), {
    "Content-Type": "text/html; charset=utf-8",
    "Cache-Control": status === 200 ? "public, max-age=3600" : "public, max-age=60",
  });
}
