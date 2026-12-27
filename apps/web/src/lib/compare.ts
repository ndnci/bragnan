"use client";

// The answers of several models to one message (ADR-0200).

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { api } from "./api";
import { TOPIC } from "./board";

export type ComparedAnswer = Schemas["ComparedAnswer"];

const COMPARED = ["compared"] as const;
const OVER = ["succeeded", "failed", "cancelled"];

/** The answers to the message of a request, the first one first, until all of them are over. */
export function useCompared(runId: string) {
  return useQuery({
    queryKey: [...COMPARED, runId],
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}/compare", { params: { path: { id: runId } } })),
    // What each one costs is known once it is over; its words come by its own stream.
    refetchInterval: (query) => (query.state.data?.some((a) => !OVER.includes(a.status)) ? 2500 : false),
  });
}

/** Asks the message of a request to other models too. */
export function useCompare(runId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["CompareRequest"]) =>
      unwrap(api.POST("/api/v1/runs/{id}/compare", { params: { path: { id: runId } }, body })),
    onSettled: () =>
      Promise.all([
        qc.invalidateQueries({ queryKey: COMPARED }),
        // Each answer is a version of the message.
        qc.invalidateQueries({ queryKey: TOPIC }),
      ]),
  });
}
