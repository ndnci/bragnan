/**
 * Whether what is done in the conversation on screen is accepted beforehand (ADR-0283), for the switch of its message
 * box and the card that asks: the same as `apps/web/src/lib/accepting.ts`.
 */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFeature } from "@/ui/composer/message";
import { useRefused } from "@/ui/failure";

export interface Accepting {
  on: boolean;
  /** It cannot be here: others write in this conversation. */
  shared: boolean;
  set: (on: boolean) => void;
}

/**
 * Null without a request, or when an administrator turned this off. `said`: what its stream said last, so that it is
 * read again when another device changed it; `sent`: how it left, until it is read.
 */
export function useAccepting(
  request: { id: string; said: boolean | null; sent?: boolean } | null,
): Accepting | null {
  const offered = useFeature("accept_all");
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const refused = useRefused();
  const id = request?.id ?? "";
  const all = ["accepting", instance?.id];
  const key = [...all, id];
  const kept = useQuery({
    queryKey: [...key, request?.said ?? null],
    queryFn: async () => {
      const run = await unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id } } }));
      return run.accept_all === undefined ? false : run.accept_all;
    },
    enabled: offered && request !== null,
    staleTime: 0,
    // Read again after a word of the stream: what was known of this request stays meanwhile.
    placeholderData: (was, query) => (query?.queryKey[2] === id ? was : undefined),
  }).data;
  const change = useMutation({
    mutationFn: (on: boolean) =>
      unwrap(api.PUT("/api/v1/runs/{id}/accept-all", { params: { path: { id } }, body: { accept_all: on } })),
    onSuccess: (run) => {
      qc.setQueriesData({ queryKey: key }, run.accept_all ?? null);
      void qc.invalidateQueries({ queryKey: all });
      void qc.invalidateQueries({ queryKey: ["inbox"] });
    },
    onError: refused,
  });
  if (!offered || !request) return null;
  return {
    on: change.isPending ? change.variables : kept === undefined ? request.sent === true : kept === true,
    shared: kept === null,
    set: (on) => change.mutate(on),
  };
}
