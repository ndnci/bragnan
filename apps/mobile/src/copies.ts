/** What connected services hold, copied into tables by the server (ADR-0243). */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { ApiError, unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";

export function useCopies() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["copies", instance?.id],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () =>
      // An instance older than the app copies nothing.
      unwrap(api.GET("/api/v1/copies")).catch((e: unknown) => {
        if (e instanceof ApiError && e.status === 404) return [];
        throw e;
      }),
  });
}

/** Stops one, or lets it go on from its last row, or does not show it any more. */
export function useCopyAct() {
  const api = useApi();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async ({ id, act }: { id: string; act: "stop" | "resume" | "forget" }) => {
      const params = { path: { id } };
      if (act === "stop") await unwrap(api.POST("/api/v1/copies/{id}/stop", { params }));
      else if (act === "resume") await unwrap(api.POST("/api/v1/copies/{id}/resume", { params }));
      else await unwrap(api.DELETE("/api/v1/copies/{id}", { params }));
    },
    onSettled: () => qc.invalidateQueries({ queryKey: ["copies"] }),
  });
}

/** The assistant looks at one that is stuck. */
export function useAskCopy() {
  const api = useApi();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, text }: { id: string; text: string }) =>
      unwrap(api.POST("/api/v1/copies/{id}/ask", { params: { path: { id } }, body: { text } })),
    onSettled: () => qc.invalidateQueries({ queryKey: ["copies"] }),
  });
}
