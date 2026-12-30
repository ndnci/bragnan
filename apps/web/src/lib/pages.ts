"use client";

import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { samePlaces, type Place } from "@bragnan/client/grid";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { api } from "./api";

/** Pages people arrange (ADR-0260, `crates/pages`). */
export type Page = Schemas["PersonPage"];
export type PageTile = Schemas["PageTile"];
export type PageRequest = Schemas["PersonPageRequest"];
export type TileRequest = Schemas["PageTileRequest"];

export const pageKeys = {
  all: ["pages"] as const,
  list: ["pages", "list"] as const,
  one: (id: string) => ["pages", "one", id] as const,
};

/** All of them, with the first words of what they hold. */
export function usePages(enabled = true) {
  return useQuery({
    queryKey: pageKeys.list,
    enabled,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/pages")),
  });
}

export function usePage(id: string) {
  return useQuery({
    queryKey: pageKeys.one(id),
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/pages/{id}", { params: { path: { id } } })),
  });
}

/** What the server says of a page after a change is what is on screen. */
function took(qc: QueryClient, page: Page) {
  qc.setQueryData(pageKeys.one(page.id), page);
  void qc.invalidateQueries({ queryKey: pageKeys.list });
}

function usePageMutation<TVars>(fn: (v: TVars) => Promise<Page>) {
  const qc = useQueryClient();
  return useMutation({ mutationFn: fn, onSuccess: (page) => took(qc, page) });
}

export const useCreatePage = () =>
  usePageMutation((body: PageRequest) => unwrap(api.POST("/api/v1/pages", { body })));

export const useUpdatePage = () =>
  usePageMutation(({ id, ...body }: PageRequest & { id: string }) =>
    unwrap(api.PATCH("/api/v1/pages/{id}", { params: { path: { id } }, body })),
  );

export function useDeletePage() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/pages/{id}", { params: { path: { id } } })),
    onSettled: () => qc.invalidateQueries({ queryKey: pageKeys.list }),
  });
}

export const useAddTile = () =>
  usePageMutation(({ page, ...body }: TileRequest & { page: string }) =>
    unwrap(api.POST("/api/v1/pages/{id}/tiles", { params: { path: { id: page } }, body })),
  );

export const useUpdateTile = (page: string) =>
  usePageMutation(({ tile, ...body }: TileRequest & { tile: string }) =>
    unwrap(
      api.PATCH("/api/v1/pages/{id}/tiles/{tile_id}", {
        params: { path: { id: page, tile_id: tile } },
        body,
      }),
    ),
  );

export const useRemoveTile = (page: string) =>
  usePageMutation((tile: string) =>
    unwrap(
      api.DELETE("/api/v1/pages/{id}/tiles/{tile_id}", { params: { path: { id: page, tile_id: tile } } }),
    ),
  );

/** Puts the tiles where they were left: on screen at once, one change after another. */
export function useArrange(id: string) {
  const qc = useQueryClient();
  const key = pageKeys.one(id);
  return useMutation({
    scope: { id: `page-${id}` },
    mutationFn: (places: Place[]) =>
      unwrap(
        api.PUT("/api/v1/pages/{id}/places", {
          params: { path: { id } },
          body: { places: places.map(({ id: tile, x, y, w, h }) => ({ id: tile, x, y, w, h })) },
        }),
      ),
    onMutate: async (places) => {
      await qc.cancelQueries({ queryKey: key });
      qc.setQueryData<Page>(key, (page) => {
        if (!page || samePlaces(page.tiles, places)) return page;
        const at = new Map(places.map((p) => [p.id, p]));
        return {
          ...page,
          tiles: page.tiles.map((t) => {
            const p = at.get(t.id);
            return p ? { ...t, x: p.x, y: p.y, w: p.w, h: p.h } : t;
          }),
        };
      });
    },
    // Somebody else changed the page meanwhile, or the place was refused: what the server has is shown.
    onSettled: () => qc.invalidateQueries({ queryKey: pageKeys.all }),
  });
}
