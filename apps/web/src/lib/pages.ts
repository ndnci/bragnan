"use client";

import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { samePlaces, type Place } from "@bragnan/client/grid";
import { ticked } from "@bragnan/client/habits";
import { unwrap, type Schemas } from "@bragnan/sdk";
import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { api } from "./api";

/** Pages people arrange (ADR-0260, `crates/pages`). */
export type Page = Schemas["PersonPage"];
export type PageTile = Schemas["PageTile"];
export type PageRequest = Schemas["PersonPageRequest"];
export type TileRequest = Schemas["PageTileRequest"];
export type PageShare = Schemas["PageShare"];
/** What a page was before a change (ADR-0291). */
export type PageVersion = Schemas["PageVersion"];
export type PageShareRequest = Schemas["PageShareRequest"];
/** A page on the web, for whoever put it there (ADR-0270). */
export type PublicPage = Schemas["PublicPage"];

export const pageKeys = {
  all: ["pages"] as const,
  list: ["pages", "list"] as const,
  one: (id: string) => ["pages", "one", id] as const,
  versions: (id: string) => ["pages", "versions", id] as const,
  habits: (id: string, tile: string) => ["pages", "habits", id, tile] as const,
  shares: (id: string) => ["pages", "shares", id] as const,
  people: (id: string, q: string) => ["pages", "people", id, q] as const,
  public: ["pages", "public"] as const,
  domains: ["pages", "domains"] as const,
};

/** The caller may add, move and change what is on it. */
export const mayChange = (page: Page) => page.access !== "see";
export const isOwn = (page: Page) => page.access === "own";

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
  void qc.invalidateQueries({ queryKey: pageKeys.versions(page.id) });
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

/** Puts a picture behind a page, or changes how the one it has is shown (ADR-0266). */
export const useSetPicture = () =>
  usePageMutation(({ id, ...body }: Schemas["PagePictureRequest"] & { id: string }) =>
    unwrap(api.PUT("/api/v1/pages/{id}/picture", { params: { path: { id } }, body })),
  );

export const useRemovePicture = () =>
  usePageMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/pages/{id}/picture", { params: { path: { id } } })),
  );

export function usePageVersions(id: string) {
  return useQuery({
    queryKey: pageKeys.versions(id),
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/pages/{id}/versions", { params: { path: { id } } })),
  });
}

/** Puts a page back as it was before a change: what it is now becomes a version too. */
export const useGoBack = (page: string) =>
  usePageMutation((version: string) =>
    unwrap(
      api.POST("/api/v1/pages/{id}/versions/{version_id}/restore", {
        params: { path: { id: page, version_id: version } },
      }),
    ),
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

/** One tick, one vote, a new line or one that goes. */
export type ItemChange = Schemas["PageItemRequest"] & { tile: string };

/** The page as it will be once a line is ticked or a vote is given: on screen before the server answers. */
function marked(page: Page, { tile, item, on }: ItemChange): Page {
  if (!item || typeof on !== "boolean") return page;
  return {
    ...page,
    tiles: page.tiles.map((t) => {
      if (t.id !== tile) return t;
      const poll = t.kind === "poll";
      const many = (t.config as { many?: boolean }).many === true;
      const others = t.marks.filter((m) =>
        // A line is ticked for everyone; a vote is one's own, and takes the place of the last one.
        poll ? !!m.by || (many ? m.item !== item : false) : m.item !== item,
      );
      return { ...t, marks: on ? [...others, { item, by: null }] : others };
    }),
  };
}

export function useChangeItem(id: string) {
  const qc = useQueryClient();
  const key = pageKeys.one(id);
  const mutationKey = ["page-items", id];
  return useMutation({
    mutationKey,
    scope: { id: `page-items-${id}` },
    mutationFn: ({ tile, ...body }: ItemChange) =>
      unwrap(
        api.PATCH("/api/v1/pages/{id}/tiles/{tile_id}/items", {
          params: { path: { id, tile_id: tile } },
          body,
        }),
      ),
    onMutate: async (change) => {
      await qc.cancelQueries({ queryKey: key });
      qc.setQueryData<Page>(key, (page) => page && marked(page, change));
    },
    // Several lines ticked one after the other: what the server says after the first does not untick the second.
    onSuccess: (page) => {
      if (qc.isMutating({ mutationKey }) === 1) took(qc, page);
    },
    onError: () => qc.invalidateQueries({ queryKey: key }),
  });
}

/** The days the caller did the habits of a widget: nobody else's are ever read. */
export function useHabits(id: string, tile: string) {
  return useQuery({
    queryKey: pageKeys.habits(id, tile),
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/pages/{id}/tiles/{tile_id}/habits", { params: { path: { id, tile_id: tile } } }),
      ),
  });
}

/** One habit done on a day, or not after all: on screen at once. */
export function useTickHabit(id: string, tile: string) {
  const qc = useQueryClient();
  const key = pageKeys.habits(id, tile);
  const mutationKey = ["page-habits", tile];
  return useMutation({
    mutationKey,
    scope: { id: `page-habits-${tile}` },
    mutationFn: (body: { item: string; day: string; on: boolean }) =>
      unwrap(
        api.PATCH("/api/v1/pages/{id}/tiles/{tile_id}/items", {
          params: { path: { id, tile_id: tile } },
          body,
        }),
      ),
    onMutate: async ({ item, day, on }) => {
      await qc.cancelQueries({ queryKey: key });
      qc.setQueryData<Schemas["PageHabits"]>(key, (was) => was && { days: ticked(was.days, item, day, on) });
    },
    onSettled: () => {
      if (qc.isMutating({ mutationKey }) === 1) void qc.invalidateQueries({ queryKey: key });
    },
  });
}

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

/** Whom a widget of turns can name: those of the page, and those of each shared space, by what their name holds. */
export function usePagePeople(id: string, q = "", enabled = true) {
  return useQuery({
    queryKey: pageKeys.people(id, q),
    enabled,
    placeholderData: keepPreviousData,
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/pages/{id}/people", { params: { path: { id }, query: { q: q || undefined } } }),
      ),
  });
}

/** The caller wants to be told of their turns of a widget, or no longer. */
export const useTellTurns = (page: string) =>
  usePageMutation(({ tile, on }: { tile: string; on: boolean }) =>
    unwrap(
      api.PUT("/api/v1/pages/{id}/tiles/{tile_id}/turn-notices", {
        params: { path: { id: page, tile_id: tile } },
        body: { on },
      }),
    ),
  );

/** Who a page is shared with, and who it can be. */
export function usePageShares(id: string) {
  return useQuery({
    queryKey: pageKeys.shares(id),
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/pages/{id}/shares", { params: { path: { id } } })),
  });
}

export function useSharePage(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: PageShareRequest) =>
      unwrap(api.PUT("/api/v1/pages/{id}/shares", { params: { path: { id } }, body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: pageKeys.all }),
  });
}

export function useStopSharingPage(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (share_id: string) =>
      unwrap(api.DELETE("/api/v1/pages/{id}/shares/{share_id}", { params: { path: { id, share_id } } })),
    onSettled: () => qc.invalidateQueries({ queryKey: pageKeys.all }),
  });
}

/** Takes a page of somebody else off the list. */
export function useLeavePage() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/pages/{id}/leave", { params: { path: { id } } })),
    onSettled: () => qc.invalidateQueries({ queryKey: pageKeys.list }),
  });
}

/** The pages of the person on the web. */
export function usePublicPages(enabled = true) {
  return useQuery({
    queryKey: pageKeys.public,
    enabled,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/me/public-pages")),
  });
}

/** The domains of this instance a page can be at (ADR-0270). */
export function usePageDomains() {
  return useQuery({
    queryKey: pageKeys.domains,
    queryFn: () => unwrap(api.GET("/api/v1/me/page-domains")),
  });
}

export function usePutPublicPage(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["PutPublicPage"]) =>
      unwrap(api.PUT("/api/v1/pages/{id}/public", { params: { path: { id } }, body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: pageKeys.all }),
  });
}

export function useRemovePublicPage() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/pages/{id}/public", { params: { path: { id } } })),
    onSettled: () => qc.invalidateQueries({ queryKey: pageKeys.all }),
  });
}
