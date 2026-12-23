"use client";

import { useQuery } from "@tanstack/react-query";
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { api } from "./api";

export type Maintenance = NonNullable<Schemas["InstanceState"]["maintenance"]>;

/** What a page knows of the server it came from (ADR-0121). */
export interface Followed {
  /** The version this page came with, then the one that answers now. */
  first: string | null;
  version: string | null;
  /** The server said that it is about to stop; kept while it is away, to say why. */
  maintenance: Maintenance | null;
  /** How many times in a row it did not answer. */
  missed: number;
}

export const NOTHING_KNOWN: Followed = { first: null, version: null, maintenance: null, missed: 0 };

/** Not answering, as opposed to refusing: the network, or a proxy with nothing behind it. */
export const isAway = (e: unknown) => e instanceof ApiError && (e.status === 0 || e.status >= 500);

/** What is known after one more question. */
export function after(before: Followed, answer: Schemas["InstanceState"] | "away" | "refused"): Followed {
  if (answer === "away") return { ...before, missed: before.missed + 1 };
  // Signed out, or a server older than the page: there is nothing to follow.
  if (answer === "refused") return { ...before, maintenance: null, missed: 0 };
  return {
    first: before.first ?? answer.version,
    version: answer.version,
    maintenance: answer.maintenance ?? null,
    missed: 0,
  };
}

export type Shown = "nothing" | "finishing" | "stopped" | "silent" | "renewed";

/** What to say of it. A server that misses one question is not away: a proxy may have hiccuped. */
export function shownOf(s: Followed): Shown {
  if (s.missed > 0 && s.maintenance) return "stopped";
  if (s.missed >= 3) return "silent";
  if (s.first !== null && s.version !== s.first) return "renewed";
  return s.maintenance ? "finishing" : "nothing";
}

/** Every half minute; every three seconds from the moment something happens. */
export const pace = (s: Followed | undefined) =>
  s && (s.missed > 0 || s.maintenance !== null) ? 3_000 : 30_000;

export function useInstanceState() {
  return useQuery<Followed>({
    queryKey: ["instance-state"],
    retry: false,
    gcTime: Infinity,
    // Asked again at the return to the page: a laptop that slept may have missed an update.
    refetchOnWindowFocus: "always",
    refetchInterval: (q) => pace(q.state.data),
    queryFn: async ({ client }) => {
      const before = client.getQueryData<Followed>(["instance-state"]) ?? NOTHING_KNOWN;
      try {
        const signal = AbortSignal.timeout(8_000);
        return after(before, await unwrap(api.GET("/api/v1/instance/state", { signal })));
      } catch (e) {
        return after(before, isAway(e) ? "away" : "refused");
      }
    },
  });
}
