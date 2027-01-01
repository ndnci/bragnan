/** Data that the widgets of pages share (ADR-0285): the same as on the web, `crates/pages/src/values.rs`. */
import { useEffect } from "react";
import { AppState } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { nextReading, type Reads } from "@bragnan/client/values";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "./state";

export type PageValue = Schemas["PageValue"];
export type PageValueRequest = Schemas["PageValueRequest"];

/** All those of the person, whatever the pages they are on. */
export function useMyValues(enabled = true) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["values", instance?.id, "mine"],
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/values")),
  });
}

/** Those a page can use; of somebody else's page, those it uses. */
export function useValuesOf(page: string) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["values", instance?.id, "page", page],
    queryFn: () => unwrap(api.GET("/api/v1/values", { params: { query: { page } } })),
  });
}

export function useSaveValue() {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, ...body }: PageValueRequest & { id?: string }) =>
      unwrap(
        id
          ? api.PATCH("/api/v1/values/{id}", { params: { path: { id } }, body })
          : api.POST("/api/v1/values", { body }),
      ),
    onSuccess: (now) => {
      // On screen at once; what is worked out from it is read again.
      qc.setQueriesData<PageValue[]>({ queryKey: ["values", instance?.id] }, (all) =>
        all?.map((v) => (v.id === now.id ? now : v)),
      );
      return qc.invalidateQueries({ queryKey: ["values", instance?.id] });
    },
  });
}

/** Reads one again in its API: when it is time, or because the person asks (`pressed`). */
export function useReadValue() {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, pressed }: { id: string; pressed: boolean }) =>
      unwrap(api.POST("/api/v1/values/{id}/read", { params: { path: { id } }, body: { pressed } })),
    // Others may have been read with it, or are worked out from it.
    onSuccess: () => qc.invalidateQueries({ queryKey: ["values", instance?.id] }),
  });
}

/** What an API answers at an address, to choose a value in it. */
export function useTryValue() {
  const api = useApi();
  return useMutation({
    mutationFn: (body: Schemas["TryPageValue"]) => unwrap(api.POST("/api/v1/values/try", { body })),
  });
}

/** Keeps what a page reads in APIs up to date, while the page is there and the app on screen (ADR-0289). */
export function useReadings(values: readonly PageValue[] | undefined, page: string) {
  const { mutate } = useReadValue();
  const next = nextReading((values ?? []) as readonly Reads[], page);
  const id = next?.id;
  const at = next?.at ?? 0;
  useEffect(() => {
    if (!id) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const read = () => {
      clearTimeout(timer);
      if (AppState.currentState !== "active") return;
      const wait = at - Date.now();
      // A timer counts to 24 days: it is asked again then.
      if (wait > 0) timer = setTimeout(read, Math.min(wait, 86_400_000));
      else mutate({ id, pressed: false });
    };
    read();
    const said = AppState.addEventListener("change", read);
    return () => {
      clearTimeout(timer);
      said.remove();
    };
  }, [id, at, mutate]);
}

export function useDeleteValue() {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/values/{id}", { params: { path: { id } } })),
    onSettled: () => qc.invalidateQueries({ queryKey: ["values", instance?.id] }),
  });
}
