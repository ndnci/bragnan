/**
 * Extra domains of the instance (Administration → Domains) send their visitors to the main one.
 * Caddy does it itself when the installer runs it; behind any other reverse proxy, page requests
 * on an extra domain reach this app, which asks the API whether the host is a verified extra
 * domain and answers with a permanent redirect to the main address, path and query kept.
 *
 * Answers are kept a minute per host, in a bounded map, so a page view costs no API call and a
 * flood of made-up hosts cannot grow the memory. When the API cannot answer, the page is served.
 */

const KEEP_MS = 60_000;
const MAX_HOSTS = 500;
const ASK_TIMEOUT_MS = 2_000;

type Answer = { main: string | null; until: number };

const answers = new Map<string, Answer>();

/** The host name of a Host header, lower-case, without its port; null when it is not one. */
export function hostName(header: string | null): string | null {
  if (!header) return null;
  const value = header.trim().toLowerCase();
  // An IPv6 literal never names an extra domain.
  if (value.startsWith("[")) return null;
  const name = value.replace(/:\d+$/, "").replace(/\.$/, "");
  return /^[a-z0-9.-]{1,253}$/.test(name) ? name : null;
}

/** Where a request for `path` (path and query) on the main address `main` goes. */
export function redirectTarget(main: string, path: string): string | null {
  let base: URL;
  try {
    base = new URL(main);
  } catch {
    return null;
  }
  if (base.protocol !== "https:" && base.protocol !== "http:") return null;
  const origin = base.origin;
  // Only a path is kept: "//other.example" or a scheme cannot move the visitor elsewhere.
  const kept = path.startsWith("/") && !path.startsWith("//") ? path : "/";
  return `${origin}${kept}`;
}

/** The main address when `host` is a verified extra domain, from the cache or the API. */
export async function mainFor(
  host: string,
  api: string,
  fetcher: typeof fetch = fetch,
  now: number = Date.now(),
): Promise<string | null> {
  const known = answers.get(host);
  if (known && known.until > now) return known.main;
  let main: string | null = null;
  let keep = true;
  try {
    const res = await fetcher(`${api}/api/v1/domains/allowed?domain=${encodeURIComponent(host)}`, {
      signal: AbortSignal.timeout(ASK_TIMEOUT_MS),
      cache: "no-store",
    });
    if (res.ok) {
      const body = (await res.json()) as { main?: unknown };
      main = typeof body.main === "string" ? body.main : null;
    } else if (res.status !== 404) {
      // Busy or unavailable: no answer is kept, the next page asks again.
      keep = false;
    }
  } catch {
    keep = false;
  }
  if (keep) {
    if (answers.size >= MAX_HOSTS) answers.clear();
    answers.set(host, { main, until: now + KEEP_MS });
  }
  return main;
}

/** Forgets the kept answers (tests). */
export function forgetHosts() {
  answers.clear();
}
