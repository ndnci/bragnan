/**
 * What a request works with (ADR-0286): its marks above the question, whether it gives a quick answer, and what changes
 * that while it works. The same as `apps/web/src/lib/hurrying.ts`.
 */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { isTerminal, type RunView } from "@bragnan/client/run";
import { FAST_OFFERED_MIN, offersFast } from "@bragnan/client/requestLimits";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFeature } from "@/ui/composer/message";
import { useRefused } from "@/ui/failure";

/** Of this request, in every place that shows it. */
const keyOf = (instance: string | undefined, id: string) => ["given", instance, id];

/** The request as the instance has it, read again when its stream says that what it works with changed. `watched`: also
 *  while it works, until it has worked long enough for a quick answer to be offered. */
export function useGiven(id: string, view: RunView | null, watched = false) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: [...keyOf(instance?.id, id), view?.changes ?? 0, view?.phase ?? null],
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id } } })),
    enabled: id !== "",
    // Read again after a word of the stream: what was known of this request stays meanwhile.
    placeholderData: (was, query) => (query?.queryKey[2] === id ? was : undefined),
    // Nothing tells that ten minutes of work have passed: it is asked when they can have, and no more after that.
    refetchInterval: ({ state: { data } }) =>
      watched && data?.status === "running" && !data.fast && !offersFast(data)
        ? Math.max(1, FAST_OFFERED_MIN - data.worked_min) * 60_000
        : false,
  }).data;
}

export interface Hurrying {
  on: boolean;
  /** It has worked for this long: a quick answer is worth offering. Null before that. */
  late: number | null;
  busy: boolean;
  set: (on: boolean) => void;
}

/** Null without a request at work, or when an administrator turned this off. */
export function useHurrying(request: { id: string; view: RunView } | null): Hurrying | null {
  const offered = useFeature("fast");
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const refused = useRefused();
  const shown = offered && request !== null && !isTerminal(request.view.phase);
  const id = request?.id ?? "";
  const run = useGiven(shown ? id : "", request?.view ?? null, true);
  const change = useMutation({
    mutationFn: (fast: boolean) =>
      unwrap(api.PATCH("/api/v1/runs/{id}/limits", { params: { path: { id } }, body: { fast } })),
    onSuccess: (now) => {
      qc.setQueriesData({ queryKey: keyOf(instance?.id, id) }, now);
    },
    onError: refused,
  });
  if (!shown) return null;
  return {
    on: change.isPending ? change.variables : run?.fast === true,
    late: run && offersFast(run) ? run.worked_min : null,
    busy: change.isPending,
    set: (on) => change.mutate(on),
  };
}
