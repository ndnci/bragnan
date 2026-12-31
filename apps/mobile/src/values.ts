/** Data that the widgets of pages share (ADR-0285): the same as on the web, `crates/pages/src/values.rs`. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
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

export function useDeleteValue() {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/values/{id}", { params: { path: { id } } })),
    onSettled: () => qc.invalidateQueries({ queryKey: ["values", instance?.id] }),
  });
}
