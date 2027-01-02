import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import {
  readAgainIn,
  withPressed,
  type Home,
  type HomeAction,
  type HomeArrangement,
  type HomeDevices,
} from "@bragnan/client/home";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./api";

export const homeKeys = {
  all: ["home"] as const,
  of: (connection: string, devices: readonly string[] | null) =>
    [...homeKeys.all, connection, devices?.join(",") ?? "every"] as const,
};

/** The devices of a home; `null`: every one that can be put on a page, to choose among them. */
export function useHome(connection: string, devices: readonly string[] | null) {
  return useQuery({
    queryKey: homeKeys.of(connection, devices),
    enabled: connection !== "",
    retry: false,
    // Nothing of Home Assistant tells Bragnan that a light was lit: one light request, only while a page shows it.
    refetchInterval: (q) => (devices ? readAgainIn(q.state.data) : false),
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/home/{id}", {
          params: { path: { id: connection }, query: devices ? { devices: devices.join(",") } : {} },
        }),
      ),
  });
}

/** What a person asked of a device by pressing. It is shown at once, and read again once it is done. */
export function useCommand(connection: string, devices: readonly string[]) {
  const qc = useQueryClient();
  const key = homeKeys.of(connection, devices);
  return useMutation({
    mutationKey: key,
    mutationFn: (body: { device: string; action: HomeAction; value?: number }) =>
      unwrap(api.POST("/api/v1/home/{id}/command", { params: { path: { id: connection } }, body })),
    onMutate: async ({ device, action, value }) => {
      await qc.cancelQueries({ queryKey: key });
      qc.setQueryData<Home>(key, (was) => was && withPressed(was, device, action, value));
    },
    onSettled: () => {
      if (qc.isMutating({ mutationKey: key }) === 1) void qc.invalidateQueries({ queryKey: homeKeys.all });
    },
  });
}

/** The homes of the person (ADR-0309): their systems, their devices, and who opens them. */
export const homesKeys = {
  all: ["homes"] as const,
  list: ["homes", "list"] as const,
  shares: (id: string) => ["homes", id, "shares"] as const,
  devices: (id: string) => ["homes", id, "devices"] as const,
  some: (id: string, devices: readonly string[] | null, all: boolean) =>
    [...homesKeys.devices(id), devices?.join(",") ?? "every", all] as const,
};

/** The homes the person can open: their own first. */
export function useHomes(enabled = true) {
  return useQuery({
    queryKey: homesKeys.list,
    enabled,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/homes")),
  });
}

/** The devices of a home as they are now: these ones, or every one (`null`); `all`: also those that are hidden. */
export function useHomeDevices(id: string, devices: readonly string[] | null, all = false) {
  return useQuery({
    queryKey: homesKeys.some(id, devices, all),
    enabled: id !== "",
    retry: false,
    // No system tells Bragnan that a light was lit: one light request, only while a screen shows it.
    refetchInterval: (q) => readAgainIn(q.state.data),
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/homes/{id}/devices", {
          params: {
            path: { id },
            query: { ...(devices && { devices: devices.join(",") }), ...(all && { all }) },
          },
        }),
      ),
  });
}

/** What a person asked of a device of a home by pressing. */
export function useCommandIn(id: string) {
  const qc = useQueryClient();
  const key = homesKeys.devices(id);
  return useMutation({
    mutationKey: key,
    mutationFn: (body: { device: string; action: HomeAction; value?: number }) =>
      unwrap(api.POST("/api/v1/homes/{id}/command", { params: { path: { id } }, body })),
    onMutate: async ({ device, action, value }) => {
      await qc.cancelQueries({ queryKey: key });
      qc.setQueriesData<HomeDevices>(
        { queryKey: key },
        (was) => was && withPressed(was, device, action, value),
      );
    },
    onSettled: () => {
      if (qc.isMutating({ mutationKey: key }) === 1) void qc.invalidateQueries({ queryKey: key });
    },
  });
}

/** What changes a home: it is read again once it is done. */
function useHomesMutation<T, R>(mutationFn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({ mutationFn, onSettled: () => qc.invalidateQueries({ queryKey: homesKeys.all }) });
}

export const useCreateHome = () =>
  useHomesMutation((name: string) => unwrap(api.POST("/api/v1/homes", { body: { name } })));

export const useRenameHome = (id: string) =>
  useHomesMutation((name: string) =>
    unwrap(api.PATCH("/api/v1/homes/{id}", { params: { path: { id } }, body: { name } })),
  );

export const useDeleteHome = (id: string) =>
  useHomesMutation(() => unwrap(api.DELETE("/api/v1/homes/{id}", { params: { path: { id } } })));

export const useLeaveHome = (id: string) =>
  useHomesMutation(() => unwrap(api.DELETE("/api/v1/homes/{id}/mine", { params: { path: { id } } })));

/** Adds a system to a home, by the connection of the person to it. */
export const useAddHub = () =>
  useHomesMutation(({ id, connection_id }: { id: string; connection_id: string }) =>
    unwrap(api.POST("/api/v1/homes/{id}/hubs", { params: { path: { id } }, body: { connection_id } })),
  );

export const useRemoveHub = (id: string) =>
  useHomesMutation((number: number) =>
    unwrap(api.DELETE("/api/v1/homes/{id}/hubs/{number}", { params: { path: { id, number } } })),
  );

/** How a device is called, where it is, and whether it is shown. */
export const useArrangeDevice = (id: string) =>
  useHomesMutation((body: HomeArrangement) =>
    unwrap(api.PUT("/api/v1/homes/{id}/devices", { params: { path: { id } }, body })),
  );

export function useHomeShares(id: string) {
  return useQuery({
    queryKey: homesKeys.shares(id),
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/homes/{id}/shares", { params: { path: { id } } })),
  });
}

export const useShareHome = (id: string) =>
  useHomesMutation((body: Schemas["HomeShareRequest"]) =>
    unwrap(api.PUT("/api/v1/homes/{id}/shares", { params: { path: { id } }, body })),
  );

export const useStopSharingHome = (id: string) =>
  useHomesMutation((share_id: string) =>
    unwrap(api.DELETE("/api/v1/homes/{id}/shares/{share_id}", { params: { path: { id, share_id } } })),
  );
