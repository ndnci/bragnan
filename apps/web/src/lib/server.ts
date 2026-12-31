// Server-side reads for the first render: the page arrives with the signed-in person, the setup
// state and what the home screen needs, so nothing pops in after hydration.

import { dehydrate, QueryClient, type DehydratedState } from "@tanstack/react-query";
import { cookies, headers } from "next/headers";
import { inboxKeys, keys, providerKeys } from "./queryKeys";

const apiUrl = process.env.BRAGNAN_API_URL ?? "http://127.0.0.1:8080";

/** GET on the API as the visitor (their cookies). `null` on any failure: the client retries. */
async function get(
  path: string,
  sent: Record<string, string>,
): Promise<{ status: number; body: unknown } | null> {
  try {
    const res = await fetch(`${apiUrl}${path}`, {
      headers: { ...sent, accept: "application/json" },
      cache: "no-store",
      signal: AbortSignal.timeout(3000),
    });
    return { status: res.status, body: res.ok ? await res.json() : null };
  } catch {
    return null;
  }
}

export type Initial =
  | { kind: "signedIn"; state: DehydratedState }
  /** Where to send a visitor without a session: `/login`, or `/setup` on a new instance. */
  | { kind: "signedOut"; to: "/login" | "/setup" }
  /** The API did not answer in time: the client loads everything itself. */
  | { kind: "unknown" };

/** What the home screen needs before it is shown. */
export async function loadHome(): Promise<Initial> {
  if (process.env.NEXT_PUBLIC_BRAGNAN_DEMO === "1") return { kind: "unknown" };
  const jar = await cookies();
  const incoming = await headers();
  const sent: Record<string, string> = {
    cookie: jar
      .getAll()
      .map((c) => `${c.name}=${c.value}`)
      .join("; "),
  };
  // Rate limits and session records see the visitor, not this server (when the API trusts the
  // proxy headers, as behind the reverse proxy).
  const forwarded = incoming.get("x-forwarded-for");
  if (forwarded) sent["x-forwarded-for"] = forwarded;
  const agent = incoming.get("user-agent");
  if (agent) sent["user-agent"] = agent;
  const qc = new QueryClient();
  const [me, setup] = await Promise.all([
    jar.has("bragnan_session") ? get("/api/v1/me", sent) : Promise.resolve({ status: 401, body: null }),
    get("/api/v1/setup/status", sent),
  ]);
  if (setup?.body) qc.setQueryData(keys.setup, setup.body);
  if (me?.status === 401) {
    if (!setup?.body) return { kind: "unknown" };
    return {
      kind: "signedOut",
      to: (setup.body as { initialized: boolean }).initialized ? "/login" : "/setup",
    };
  }
  if (!me?.body) return { kind: "unknown" };
  qc.setQueryData(keys.me, me.body);
  const [providers, catalog, count] = await Promise.all([
    get("/api/v1/providers", sent),
    get("/api/v1/providers/catalog", sent),
    get("/api/v1/notifications/count", sent),
  ]);
  if (providers?.body) qc.setQueryData(providerKeys.list, providers.body);
  if (catalog?.body) qc.setQueryData(providerKeys.catalog, catalog.body);
  if (count?.body) qc.setQueryData(inboxKeys.count, count.body);
  return { kind: "signedIn", state: dehydrate(qc) };
}

/** What may be said of a page on the web before it is opened (ADR-0270); nothing without one, or when the API is late. */
export async function publicPageHead(
  slug: string,
): Promise<{ listed: boolean; name?: string | null } | null> {
  const head = await get(`/api/v1/shared/page/${encodeURIComponent(slug)}`, {});
  return head?.status === 200 ? (head.body as { listed: boolean; name?: string | null }) : null;
}
