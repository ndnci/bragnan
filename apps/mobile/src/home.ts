/** The devices of a person's home (ADR-0306), read and commanded through the Home Assistant they connected, as on the web. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { readAgainIn, withPressed, type Home, type HomeAction } from "@bragnan/client/home";
import { unwrap } from "@bragnan/sdk";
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
