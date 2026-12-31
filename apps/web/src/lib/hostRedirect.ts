/**
 * Extra domains of the instance (Administration → Domains) send their visitors to the main one.
 * Caddy does it itself when the installer runs it; behind any other reverse proxy, page requests
 * on an extra domain reach this app, which asks the API whether the host is a verified extra
 * domain and answers with a permanent redirect to the main address, path and query kept.
 *
 * A domain with a page of its own (ADR-0270) opens it at its root, and redirects everything else.
 *
 * Answers are kept a minute per host, in a bounded map, so a page view costs no API call and a
 * flood of made-up hosts cannot grow the memory. When the API cannot answer, the page is served.
 */

const KEEP_MS = 60_000;
const MAX_HOSTS = 500;
const ASK_TIMEOUT_MS = 2_000;

/** What is at an extra domain: where it redirects, and the page it opens at its root when it has one. */
export type Elsewhere = { main: string; page: string | null };
type Answer = { found: Elsewhere | null; until: number };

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

/** What `host` opens when it is a verified extra domain, from the cache or the API. */
export async function elsewhere(
  host: string,
  api: string,
  fetcher: typeof fetch = fetch,
  now: number = Date.now(),
): Promise<Elsewhere | null> {
  const known = answers.get(host);
  if (known && known.until > now) return known.found;
  let found: Elsewhere | null = null;
  let keep = true;
  try {
    const res = await fetcher(`${api}/api/v1/domains/allowed?domain=${encodeURIComponent(host)}`, {
      signal: AbortSignal.timeout(ASK_TIMEOUT_MS),
      cache: "no-store",
    });
    if (res.ok) {
      const body = (await res.json()) as { main?: unknown; page?: unknown };
      const page = typeof body.page === "string" && /^[a-z0-9-]{10,64}$/.test(body.page) ? body.page : null;
      found = typeof body.main === "string" ? { main: body.main, page } : null;
    } else if (res.status !== 404) {
      // Busy or unavailable: no answer is kept, the next page asks again.
      keep = false;
    }
  } catch {
    keep = false;
  }
  if (keep) {
    if (answers.size >= MAX_HOSTS) answers.clear();
    answers.set(host, { found, until: now + KEEP_MS });
  }
  return found;
}

/** Forgets the kept answers (tests). */
export function forgetHosts() {
  answers.clear();
}
