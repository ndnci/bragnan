/**
 * What the pages may show in a frame besides this site: the players an answer can open (ADR-0180), as the API says.
 * Kept a minute, so that a page view costs no call. While the API does not answer, what it said last stands, and
 * nothing before that: a player that is not allowed shows its link.
 */
const KEEP_MS = 60_000;
const ASK_TIMEOUT_MS = 2_000;
const ORIGIN = /^https:\/\/[a-z0-9-]+(\.[a-z0-9-]+)+$/;

let known: { origins: string[]; until: number } = { origins: [], until: 0 };

export async function playerFrames(
  api: string,
  fetcher: typeof fetch = fetch,
  now: number = Date.now(),
): Promise<string[]> {
  if (known.until > now) return known.origins;
  let { origins } = known;
  try {
    const res = await fetcher(`${api}/api/v1/players`, {
      signal: AbortSignal.timeout(ASK_TIMEOUT_MS),
      cache: "no-store",
    });
    if (res.ok) {
      const said = ((await res.json()) as { origins?: unknown }).origins;
      // Written in a header: an address, or nothing.
      origins = Array.isArray(said) ? said.filter((o) => typeof o === "string" && ORIGIN.test(o)) : [];
    }
  } catch {
    // Asked again in a minute, not by every page while the API is down.
  }
  known = { origins, until: now + KEEP_MS };
  return origins;
}

/** Forgets what was said (tests). */
export function forgetPlayers() {
  known = { origins: [], until: 0 };
}
