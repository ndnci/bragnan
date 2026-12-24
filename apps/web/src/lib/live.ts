"use client";

import { appOfPlace } from "@bragnan/client/answerApp";
import { followed, nextReading, type Followed } from "@bragnan/client/live";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { api } from "./api";

/** A view as its answer holds it: its name, and its body word for word. */
export interface WrittenView {
  name: string;
  body: string;
}

const key = (place: string, view: WrittenView) => ["live", place, view.name, view.body] as const;

/** The page of an app reads and sends like an answer, at addresses of its own (ADR-0139). */
function readAt(place: string, body: Schemas["ReadLiveView"]) {
  const app_id = appOfPlace(place);
  return unwrap(
    app_id
      ? api.POST("/api/v1/apps/{app_id}/live", { params: { path: { app_id } }, body })
      : api.POST("/api/v1/runs/{id}/live", { params: { path: { id: place } }, body }),
  );
}

function settleAt(place: string, body: Schemas["SettleLiveView"]) {
  const app_id = appOfPlace(place);
  return unwrap(
    app_id
      ? api.PUT("/api/v1/apps/{app_id}/live", { params: { path: { app_id } }, body })
      : api.PUT("/api/v1/runs/{id}/live", { params: { path: { id: place } }, body }),
  );
}

function pressAt(place: string, body: Schemas["PressAnswerButton"]) {
  const app_id = appOfPlace(place);
  return unwrap(
    app_id
      ? api.POST("/api/v1/apps/{app_id}/press", { params: { path: { app_id } }, body })
      : api.POST("/api/v1/runs/{id}/press", { params: { path: { id: place } }, body }),
  );
}

const read = async (
  qc: QueryClient,
  place: string,
  view: WrittenView,
  why: Schemas["LiveWhy"],
  approve = false,
): Promise<Followed> => {
  const now = await readAt(place, { ...view, why, approve });
  return followed(now, why === "pressed" ? undefined : qc.getQueryData<Followed>(key(place, view)));
};

/** What a live view shows, read again by itself while `seen` (ADR-0138). */
export function useLiveView(place: string, view: WrittenView, seen: boolean, enabled: boolean) {
  const qc = useQueryClient();
  const queryKey = key(place, view);
  const query = useQuery({
    queryKey,
    queryFn: () => read(qc, place, view, qc.getQueryData(queryKey) ? "again" : "opened"),
    enabled,
    retry: false,
    staleTime: Infinity,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    refetchInterval: (q) => seen && !q.state.error && nextReading(q.state.data),
  });
  const again = useMutation({
    mutationFn: (approve: boolean) => read(qc, place, view, "pressed", approve),
    onSuccess: (now) => qc.setQueryData(queryKey, now),
  });
  const settle = useMutation({
    mutationFn: (times: { keep: number; every: number }) => settleAt(place, { ...view, ...times }),
    onSuccess: (_, times) =>
      qc.setQueryData<Followed>(queryKey, (now) => now && { ...now, ...times, failures: 0 }),
  });
  return { query, again, settle };
}

/** A press on a button that sends to an API; the other parts of the answer are read again after it. */
export function usePressButton(place: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["PressAnswerButton"]) => pressAt(place, body),
    onSuccess: (pressed) => {
      if (pressed.state === "done") void qc.invalidateQueries({ queryKey: ["live", place] });
    },
  });
}
