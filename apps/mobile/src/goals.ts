/** The person's goals (ADR-0193): where they stand, and what may be done with one. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { goesOn } from "@bragnan/client/goals";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "./state";

/** Followed while one of them goes on by itself. */
export function useGoals() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["goals", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/goals")),
    refetchInterval: (q) => (q.state.data?.goals.some(goesOn) ? 5_000 : false),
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
