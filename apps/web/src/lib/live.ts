"use client";

import { followed, nextReading, type Followed } from "@bragnan/client/live";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { api } from "./api";

/** A view as its answer holds it: its name, and its body word for word. */
export interface WrittenView {
  name: string;
  body: string;
}

const key = (run: string, view: WrittenView) => ["live", run, view.name, view.body] as const;

const read = async (
  qc: QueryClient,
  run: string,
  view: WrittenView,
  why: Schemas["LiveWhy"],
  approve = false,
): Promise<Followed> => {
  const now = await unwrap(
    api.POST("/api/v1/runs/{id}/live", { params: { path: { id: run } }, body: { ...view, why, approve } }),
  );
  return followed(now, why === "pressed" ? undefined : qc.getQueryData<Followed>(key(run, view)));
};

/** What a live view shows, read again by itself while `seen` (ADR-0138). */
export function useLiveView(run: string, view: WrittenView, seen: boolean, enabled: boolean) {
  const qc = useQueryClient();
  const queryKey = key(run, view);
  const query = useQuery({
    queryKey,
    queryFn: () => read(qc, run, view, qc.getQueryData(queryKey) ? "again" : "opened"),
    enabled,
    retry: false,
    staleTime: Infinity,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    refetchInterval: (q) => seen && !q.state.error && nextReading(q.state.data),
  });
  const again = useMutation({
    mutationFn: (approve: boolean) => read(qc, run, view, "pressed", approve),
    onSuccess: (now) => qc.setQueryData(queryKey, now),
  });
  const settle = useMutation({
    mutationFn: (times: { keep: number; every: number }) =>
      unwrap(
        api.PUT("/api/v1/runs/{id}/live", { params: { path: { id: run } }, body: { ...view, ...times } }),
      ),
    onSuccess: (_, times) =>
      qc.setQueryData<Followed>(queryKey, (now) => now && { ...now, ...times, failures: 0 }),
  });
  return { query, again, settle };
}

/** A press on a button that sends to an API; the other parts of the answer are read again after it. */
export function usePressButton(run: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["PressAnswerButton"]) =>
      unwrap(api.POST("/api/v1/runs/{id}/press", { params: { path: { id: run } }, body })),
    onSuccess: (pressed) => {
      if (pressed.state === "done") void qc.invalidateQueries({ queryKey: ["live", run] });
    },
  });
}
