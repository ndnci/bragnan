/** Pages people arrange (ADR-0260): the same as on the web, one tile under the other. */
import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import type { Place } from "@bragnan/client/grid";
import { ticked } from "@bragnan/client/habits";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "./state";

export type Page = Schemas["PersonPage"];
export type PageTile = Schemas["PageTile"];
export type PageRequest = Schemas["PersonPageRequest"];
/** What a page was before a change (ADR-0291). */
export type PageVersion = Schemas["PageVersion"];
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
      void qc.invalidateQueries({ queryKey: ["pages", instance?.id, page.id, "versions"] });
    },
  });
}

export function usePageVersions(id: string) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["pages", instance?.id, id, "versions"],
    queryFn: () => unwrap(api.GET("/api/v1/pages/{id}/versions", { params: { path: { id } } })),
  });
}

/** Puts a page back as it was before a change: what it is now becomes a version too. */
export const useGoBack = (page: string) =>
  usePageChange((api, version: string) =>
    unwrap(
      api.POST("/api/v1/pages/{id}/versions/{version_id}/restore", {
        params: { path: { id: page, version_id: version } },
      }),
    ),
  );

export const useSavePage = (id?: string) =>
  usePageChange((api, body: PageRequest) =>
    unwrap(
      id
        ? api.PATCH("/api/v1/pages/{id}", { params: { path: { id } }, body })
        : api.POST("/api/v1/pages", { body }),
    ),
  );

/** Puts a picture behind a page or changes how it is shown; `null` takes it off (ADR-0266). */
export const useSetPicture = () =>
  usePageChange((api, { id, change }: { id: string; change: Schemas["PagePictureRequest"] | null }) => {
    const params = { path: { id } };
    return unwrap(
      change
        ? api.PUT("/api/v1/pages/{id}/picture", { params, body: change })
        : api.DELETE("/api/v1/pages/{id}/picture", { params }),
    );
  });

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

/** One tick, one vote, a new line or one that goes (ADR-0288). */
export type ItemChange = Schemas["PageItemRequest"] & { tile: string };

export const useChangeItem = (page: string) =>
  usePageChange((api, { tile, ...body }: ItemChange) =>
    unwrap(
      api.PATCH("/api/v1/pages/{id}/tiles/{tile_id}/items", {
        params: { path: { id: page, tile_id: tile } },
        body,
      }),
    ),
  );

/** The caller wants to be told of their turns of a widget (ADR-0308), or no longer. */
export const useTellTurns = (page: string) =>
  usePageChange((api, { tile, on }: { tile: string; on: boolean }) =>
    unwrap(
      api.PUT("/api/v1/pages/{id}/tiles/{tile_id}/turn-notices", {
        params: { path: { id: page, tile_id: tile } },
        body: { on },
      }),
    ),
  );

/** Whom a widget of turns can name: those of the page, and those of each shared space, by what their name holds. */
export function usePagePeople(page: string, q = "", enabled = true) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["pages", instance?.id, page, "people", q],
    enabled,
    placeholderData: keepPreviousData,
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/pages/{id}/people", {
          params: { path: { id: page }, query: { q: q || undefined } },
        }),
      ),
  });
}

/** The days the caller did the habits of a widget (ADR-0304): nobody else's are ever read. */
export function usePageHabits(page: string, tile: string) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["pages", "habits", instance?.id, page, tile],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/pages/{id}/tiles/{tile_id}/habits", {
          params: { path: { id: page, tile_id: tile } },
        }),
      ),
  });
}

/** Ticks a day of a habit, or takes it back: on screen at once. */
export function useTickHabit(page: string, tile: string) {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const key = ["pages", "habits", instance?.id, page, tile];
  const mutationKey = ["page-habits", tile];
  return useMutation({
    mutationKey,
    scope: { id: `page-habits-${tile}` },
    mutationFn: (body: { item: string; day: string; on: boolean }) =>
      unwrap(
        api.PATCH("/api/v1/pages/{id}/tiles/{tile_id}/items", {
          params: { path: { id: page, tile_id: tile } },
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

/** The caller may add, move and change what is on it; an older instance says nothing, and has only one's own. */
export const mayChange = (page: Page) => page.access !== "see";
export const isOwn = (page: Page) => !page.owner;

/** Who a page is shared with, and who it can be (ADR-0270). */
export function usePageShares(id: string) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["pages", instance?.id, id, "shares"],
    queryFn: () => unwrap(api.GET("/api/v1/pages/{id}/shares", { params: { path: { id } } })),
  });
}

/** The pages of the person on the web. */
export function usePublicPages() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["pages", instance?.id, "public"],
    queryFn: () => unwrap(api.GET("/api/v1/me/public-pages")),
  });
}

/** The domains of this instance a page can be at. */
export function usePageDomains() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["pages", instance?.id, "domains"],
    queryFn: () => unwrap(api.GET("/api/v1/me/page-domains")),
  });
}

/** What changes who sees a page: every page is read again after it. */
function useSharing<T>(change: (api: ReturnType<typeof useApi>, given: T) => Promise<unknown>) {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (given: T) => change(api, given),
    onSettled: () => qc.invalidateQueries({ queryKey: ["pages", instance?.id] }),
  });
}

export const useSharePage = (id: string) =>
  useSharing((api, body: Schemas["PageShareRequest"]) =>
    unwrap(api.PUT("/api/v1/pages/{id}/shares", { params: { path: { id } }, body })),
  );
export const useStopSharing = (id: string) =>
  useSharing((api, share_id: string) =>
    unwrap(api.DELETE("/api/v1/pages/{id}/shares/{share_id}", { params: { path: { id, share_id } } })),
  );
export const useLeavePage = () =>
  useSharing((api, id: string) => unwrap(api.POST("/api/v1/pages/{id}/leave", { params: { path: { id } } })));
export const usePublish = (id: string) =>
  useSharing((api, body: Schemas["PutPublicPage"]) =>
    unwrap(api.PUT("/api/v1/pages/{id}/public", { params: { path: { id } }, body })),
  );
export const useUnpublish = () =>
  useSharing((api, id: string) =>
    unwrap(api.DELETE("/api/v1/pages/{id}/public", { params: { path: { id } } })),
  );

/** The person signed in: what they may do, and what their instance has. */
export function useMe() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) }).data;
}

/** Whether the person may put a page on the web here (ADR-0270). */
export function useWebHere(): boolean {
  const me = useMe();
  return !!me?.features?.includes("public_pages") && !!me.role?.capabilities.includes("share_links");
}

/** Whether this person has pages: an older instance has none, and they can be turned off. */
export function usePagesHere(): boolean {
  const me = useMe();
  const hidden: string[] = me?.user.preferences.hidden_features ?? [];
  return !!me?.features?.includes("pages") && !hidden.includes("pages");
}
