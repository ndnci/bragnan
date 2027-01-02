/** Conversations of the shared spaces (ADR-0271): the same as on the web. */
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "./state";

export type Space = Schemas["WorkspaceDto"];
export type SpaceThread = Schemas["SpaceThread"];
export type Said = Schemas["SpaceThreadSaid"];
export type SpaceAutomation = Schemas["SpaceAutomation"];

/** Those the person shares with others, and whether their conversations are on; nothing until it is known. */
export function useShared(): { spaces: Space[]; talks: boolean } | null {
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  if (!me.data) return null;
  const { features, user, workspaces } = me.data;
  return {
    spaces: workspaces.filter((w) => w.kind !== "personal"),
    talks:
      !!features?.includes("space_threads") && !user.preferences.hidden_features?.includes("space_threads"),
  };
}

/** Those where conversations are on; nothing until it is known. */
export function useSpaces(): Space[] | null {
  const shared = useShared();
  return shared && (shared.talks ? shared.spaces : []);
}

export function useThreads(space: string | undefined) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["threads", instance?.id, "list", space],
    enabled: !!space,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () =>
      unwrap(api.GET("/api/v1/workspaces/{id}/threads", { params: { path: { id: space ?? "" } } })),
  });
}

/** The automations that answer everybody in a space. */
export function useSpaceAutomations(space: string) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["threads", instance?.id, "automations", space],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () =>
      unwrap(api.GET("/api/v1/workspaces/{id}/automations", { params: { path: { id: space } } })),
  });
}

/** What was said in one, the last of it first; what comes before is asked for. */
export function useThread(id: string) {
  const api = useApi();
  const { instance } = useApp();
  return useInfiniteQuery({
    queryKey: ["threads", instance?.id, "one", id],
    refetchInterval: LIVE_REREAD_MS,
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }) =>
      unwrap(api.GET("/api/v1/threads/{id}", { params: { path: { id }, query: { before: pageParam } } })),
    getNextPageParam: (page) => (page.more ? page.said[0]?.asked_at : undefined),
  });
}

function useChange<T>(change: (api: ReturnType<typeof useApi>, given: T) => Promise<unknown>) {
  const api = useApi();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (given: T) => change(api, given),
    onSettled: () => qc.invalidateQueries({ queryKey: ["threads"] }),
  });
}

export const useRenameThread = (id: string) =>
  useChange((api, title: string) =>
    unwrap(api.PATCH("/api/v1/threads/{id}", { params: { path: { id } }, body: { title } })),
  );

/** Read up to now, or told of what is written in it from now on. */
export const useMarkThread = (id: string) =>
  useChange((api, body: { seen?: boolean; told?: boolean }) =>
    unwrap(
      api.PUT("/api/v1/threads/{id}/mark", { params: { path: { id } }, body: { seen: false, ...body } }),
    ),
  );

export const useDeleteThread = (id: string) =>
  useChange((api) => unwrap(api.DELETE("/api/v1/threads/{id}", { params: { path: { id } } })));

export const usePauseSpaceAutomation = (space: string) =>
  useChange((api, automation: string) =>
    unwrap(
      api.POST("/api/v1/workspaces/{id}/automations/{automation_id}/pause", {
        params: { path: { id: space, automation_id: automation } },
      }),
    ),
  );

/** Told of what one of them answers, or no longer: for this person alone. */
export const useTellOfAutomation = (space: string) =>
  useChange((api, { id, told }: { id: string; told: boolean }) =>
    unwrap(
      api.PUT("/api/v1/workspaces/{id}/automations/{automation_id}/told", {
        params: { path: { id: space, automation_id: id } },
        body: { told },
      }),
    ),
  );

/** Told in this person's morning brief, or alone (ADR-0274). */
export const useSpaceAutomationInBrief = (space: string) =>
  useChange((api, { id, told }: { id: string; told: boolean }) =>
    unwrap(
      api.PUT("/api/v1/workspaces/{id}/automations/{automation_id}/in-brief", {
        params: { path: { id: space, automation_id: id } },
        body: { in_brief: told },
      }),
    ),
  );
