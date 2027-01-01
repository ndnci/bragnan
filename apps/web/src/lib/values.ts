"use client";

import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { nextReading, type Reads } from "@bragnan/client/values";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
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

/** Reads one again in its API: when it is time, or because the person asks (`pressed`). */
export function useReadValue() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, pressed }: { id: string; pressed: boolean }) =>
      unwrap(api.POST("/api/v1/values/{id}/read", { params: { path: { id } }, body: { pressed } })),
    // Others may have been read with it, or are worked out from it.
    onSuccess: () => qc.invalidateQueries({ queryKey: valueKeys.all }),
  });
}

/** What an API answers at an address, to choose a value in it. */
export function useTryValue() {
  return useMutation({
    mutationFn: (body: Schemas["TryPageValue"]) => unwrap(api.POST("/api/v1/values/try", { body })),
  });
}

/** Keeps what a page reads in APIs up to date, while the page is there and seen (ADR-0289). */
export function useReadings(values: readonly PageValue[] | undefined, page: string) {
  const { mutate } = useReadValue();
  const next = nextReading((values ?? []) as readonly Reads[], page);
  const id = next?.id;
  const at = next?.at ?? 0;
  useEffect(() => {
    if (!id) return;
    let timer = 0;
    const read = () => {
      window.clearTimeout(timer);
      if (document.visibilityState !== "visible") return;
      const wait = at - Date.now();
      // A timer counts to 24 days: it is asked again then.
      if (wait > 0) timer = window.setTimeout(read, Math.min(wait, 86_400_000));
      else mutate({ id, pressed: false });
    };
    read();
    document.addEventListener("visibilitychange", read);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", read);
    };
  }, [id, at, mutate]);
}

export function useDeleteValue() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/values/{id}", { params: { path: { id } } })),
    onSettled: () => qc.invalidateQueries({ queryKey: valueKeys.all }),
  });
}
