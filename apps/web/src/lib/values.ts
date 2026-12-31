"use client";

import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./api";

/** Data that the widgets of pages share (ADR-0285, `crates/pages/src/values.rs`). */
export type PageValue = Schemas["PageValue"];
export type PageValueRequest = Schemas["PageValueRequest"];

export const valueKeys = {
  all: ["values"] as const,
  mine: ["values", "mine"] as const,
  page: (id: string) => ["values", "page", id] as const,
};

/** All those of the person, whatever the pages they are on. */
export function useMyValues(enabled = true) {
  return useQuery({
    queryKey: valueKeys.mine,
    enabled,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/values")),
  });
}

/** Those a page can use; of somebody else's page, those it uses. */
export function useValuesOf(page: string) {
  return useQuery({
    queryKey: valueKeys.page(page),
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/values", { params: { query: { page } } })),
  });
}

export function useCreateValue() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: PageValueRequest) => unwrap(api.POST("/api/v1/values", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: valueKeys.all }),
  });
}

export function useUpdateValue() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, ...body }: PageValueRequest & { id: string }) =>
      unwrap(api.PATCH("/api/v1/values/{id}", { params: { path: { id } }, body })),
    onSuccess: (now) => {
      // On screen at once; what is worked out from it is read again.
      qc.setQueriesData<PageValue[]>({ queryKey: valueKeys.all }, (all) =>
        all?.map((v) => (v.id === now.id ? now : v)),
      );
      return qc.invalidateQueries({ queryKey: valueKeys.all });
    },
  });
}

export function useDeleteValue() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/values/{id}", { params: { path: { id } } })),
    onSettled: () => qc.invalidateQueries({ queryKey: valueKeys.all }),
  });
}
