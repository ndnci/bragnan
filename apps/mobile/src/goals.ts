/** The person's goals (ADR-0193): where they stand, and what may be done with one. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "./state";

export function useGoals() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["goals", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/goals")),
    refetchInterval: LIVE_REREAD_MS,
  });
}

export function useChangeGoal() {
  const api = useApi();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, action }: { id: string; action: Schemas["GoalAction"] }) =>
      unwrap(api.PATCH("/api/v1/goals/{id}", { params: { path: { id } }, body: { action } })),
    onSettled: () => qc.invalidateQueries({ queryKey: ["goals"] }),
  });
}
