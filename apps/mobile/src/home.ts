/** The homes of a person (ADR-0309) and the devices of a Home Assistant they connected (ADR-0306), as on the web. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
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
import { useApi, useApp } from "./state";

/** `null`: every device that can be put on a page, to choose among them. */
const keyOf = (instance: string | undefined, connection: string, devices: readonly string[] | null) => [
  "home",
  instance,
  connection,
  devices?.join(",") ?? "every",
];

export function useHome(connection: string, devices: readonly string[] | null) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: keyOf(instance?.id, connection, devices),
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
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const key = keyOf(instance?.id, connection, devices);
  return useMutation({
    mutationKey: key,
    mutationFn: (body: { device: string; action: HomeAction; value?: number }) =>
      unwrap(api.POST("/api/v1/home/{id}/command", { params: { path: { id: connection } }, body })),
    onMutate: async ({ device, action, value }) => {
      await qc.cancelQueries({ queryKey: key });
      qc.setQueryData<Home>(key, (was) => was && withPressed(was, device, action, value));
    },
    onSettled: () => {
      if (qc.isMutating({ mutationKey: key }) === 1) void qc.invalidateQueries({ queryKey: ["home"] });
    },
  });
}

/** The homes the person can open: their own first. The stream says when to read them again. */
export function useHomes() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["homes", instance?.id, "list"],
    retry: false,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/homes")),
  });
}

const devicesOf = (instance: string | undefined, id: string) => ["homes", instance, id, "devices"];

/** The devices of a home as they are now: these ones, or every one (`null`); `all`: also those that are hidden. */
export function useHomeDevices(id: string, devices: readonly string[] | null, all = false) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: [...devicesOf(instance?.id, id), devices?.join(",") ?? "every", all],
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
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const key = devicesOf(instance?.id, id);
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

/** What changes a home: everything about homes is read again once it is done. */
function useHomesChange<T, R>(change: (api: ReturnType<typeof useApi>, given: T) => Promise<R>) {
  const api = useApi();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (given: T) => change(api, given),
    onSettled: () => qc.invalidateQueries({ queryKey: ["homes"] }),
  });
}

export const useCreateHome = () =>
  useHomesChange((api, name: string) => unwrap(api.POST("/api/v1/homes", { body: { name } })));

export const useRenameHome = (id: string) =>
  useHomesChange((api, name: string) =>
    unwrap(api.PATCH("/api/v1/homes/{id}", { params: { path: { id } }, body: { name } })),
  );

export const useDeleteHome = (id: string) =>
  useHomesChange((api) => unwrap(api.DELETE("/api/v1/homes/{id}", { params: { path: { id } } })));

export const useLeaveHome = (id: string) =>
  useHomesChange((api) => unwrap(api.DELETE("/api/v1/homes/{id}/mine", { params: { path: { id } } })));

export const useAddHub = (id: string) =>
  useHomesChange((api, connection_id: string) =>
    unwrap(api.POST("/api/v1/homes/{id}/hubs", { params: { path: { id } }, body: { connection_id } })),
  );

export const useRemoveHub = (id: string) =>
  useHomesChange((api, number: number) =>
    unwrap(api.DELETE("/api/v1/homes/{id}/hubs/{number}", { params: { path: { id, number } } })),
  );

/** How a device is called, where it is, and whether it is shown. */
export const useArrangeDevice = (id: string) =>
  useHomesChange((api, body: HomeArrangement) =>
    unwrap(api.PUT("/api/v1/homes/{id}/devices", { params: { path: { id } }, body })),
  );

export function useHomeShares(id: string) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["homes", instance?.id, id, "shares"],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/homes/{id}/shares", { params: { path: { id } } })),
  });
}

export const useShareHome = (id: string) =>
  useHomesChange((api, body: Schemas["HomeShareRequest"]) =>
    unwrap(api.PUT("/api/v1/homes/{id}/shares", { params: { path: { id } }, body })),
  );

export const useStopSharingHome = (id: string) =>
  useHomesChange((api, share_id: string) =>
    unwrap(api.DELETE("/api/v1/homes/{id}/shares/{share_id}", { params: { path: { id, share_id } } })),
  );
