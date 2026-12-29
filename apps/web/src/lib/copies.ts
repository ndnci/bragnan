"use client";

import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { unwrap } from "@bragnan/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./api";

/** What connected services hold, copied into tables by the server (ADR-0243). */
export const copyKeys = { all: ["copies"] as const };

/** Each page that is copied is told by the server. */
export const useCopies = () =>
  useQuery({
    queryKey: copyKeys.all,
    queryFn: () => unwrap(api.GET("/api/v1/copies")),
    refetchInterval: LIVE_REREAD_MS,
  });

function useCopyMutation<TVars, TOut>(fn: (v: TVars) => Promise<TOut>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSettled: () => qc.invalidateQueries({ queryKey: copyKeys.all }),
  });
}

export const useStopCopy = () =>
  useCopyMutation((id: string) => unwrap(api.POST("/api/v1/copies/{id}/stop", { params: { path: { id } } })));

/** From the last row that was copied. */
export const useResumeCopy = () =>
  useCopyMutation((id: string) =>
    unwrap(api.POST("/api/v1/copies/{id}/resume", { params: { path: { id } } })),
  );

/** What it copied stays. */
export const useForgetCopy = () =>
  useCopyMutation((id: string) => unwrap(api.DELETE("/api/v1/copies/{id}", { params: { path: { id } } })));

/** The assistant looks at one that is stuck. */
export const useAskCopy = () =>
  useCopyMutation(({ id, text }: { id: string; text: string }) =>
    unwrap(api.POST("/api/v1/copies/{id}/ask", { params: { path: { id } }, body: { text } })),
  );
