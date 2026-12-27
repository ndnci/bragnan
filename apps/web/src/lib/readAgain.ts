import type { QueryClient, QueryKey } from "@tanstack/react-query";

/**
 * Reads something again after it was changed, even while it is being read for the first time. `invalidateQueries`
 * alone keeps that first reading, which began before the change: a job that had just started was then never seen,
 * and its window stayed on its first step.
 */
export async function readAgain(client: QueryClient, queryKey: QueryKey): Promise<void> {
  await client.cancelQueries({ queryKey, exact: true });
  await client.invalidateQueries({ queryKey });
}
