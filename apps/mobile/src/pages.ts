/** Pages people arrange (ADR-0260): the same as on the web, one tile under the other. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { Place } from "@bragnan/client/grid";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "./state";

export type Page = Schemas["PersonPage"];
export type PageTile = Schemas["PageTile"];
export type PageRequest = Schemas["PersonPageRequest"];
export type TileRequest = Schemas["PageTileRequest"];

/** All of them, with the first words of what they hold; the stream says when to read them again. */
export function usePages(enabled = true) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["pages", instance?.id, "list"],
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/pages")),
  });
}

export function usePage(id: string) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["pages", instance?.id, id],
    queryFn: () => unwrap(api.GET("/api/v1/pages/{id}", { params: { path: { id } } })),
  });
}

/** What is changed on a page: the server gives it whole, and that is what is shown. */
export function usePageChange<T>(change: (api: ReturnType<typeof useApi>, given: T) => Promise<Page>) {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (given: T) => change(api, given),
    onSuccess: (page) => {
      qc.setQueryData(["pages", instance?.id, page.id], page);
      void qc.invalidateQueries({ queryKey: ["pages", instance?.id, "list"] });
    },
  });
}

export const useSavePage = (id?: string) =>
  usePageChange((api, body: PageRequest) =>
    unwrap(
      id
        ? api.PATCH("/api/v1/pages/{id}", { params: { path: { id } }, body })
        : api.POST("/api/v1/pages", { body }),
    ),
  );

/** Adds a tile to a page, or changes one of it. */
export const useSaveTile = () =>
  usePageChange((api, { page, tile, ...body }: TileRequest & { page: string; tile?: string }) =>
    unwrap(
      tile
        ? api.PATCH("/api/v1/pages/{id}/tiles/{tile_id}", {
            params: { path: { id: page, tile_id: tile } },
            body,
          })
        : api.POST("/api/v1/pages/{id}/tiles", { params: { path: { id: page } }, body }),
    ),
  );

export const useRemoveTile = (page: string) =>
  usePageChange((api, tile: string) =>
    unwrap(
      api.DELETE("/api/v1/pages/{id}/tiles/{tile_id}", { params: { path: { id: page, tile_id: tile } } }),
    ),
  );

export const useArrange = (page: string) =>
  usePageChange((api, places: readonly Place[]) =>
    unwrap(
      api.PUT("/api/v1/pages/{id}/places", {
        params: { path: { id: page } },
        body: { places: places.map(({ id, x, y, w, h }) => ({ id, x, y, w, h })) },
      }),
    ),
  );

export function useDeletePage() {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/pages/{id}", { params: { path: { id } } })),
    onSettled: () => qc.invalidateQueries({ queryKey: ["pages", instance?.id, "list"] }),
  });
}

/** Whether this person has pages: an older instance has none, and they can be turned off. */
export function usePagesHere(): boolean {
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const hidden: string[] = me.data?.user.preferences.hidden_features ?? [];
  return !!me.data?.features?.includes("pages") && !hidden.includes("pages");
}
