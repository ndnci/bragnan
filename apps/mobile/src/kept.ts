/** The texts that Bragnan keeps up to date on a page (ADR-0307), as on the web. */
import { AppState } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import type { NewKeptText } from "@bragnan/client/kept";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "./state";

/** A text that an automation of the person last wrote. It waits once nobody looks at it: an app in the background says so. */
export function useKeptText(id: string | undefined) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["automations", instance?.id, "kept", id ?? ""],
    enabled: !!id,
    retry: false,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/kept-texts/{id}", {
          params: {
            path: { id: id ?? "" },
            query: AppState.currentState === "background" ? { unseen: true } : {},
          },
        }),
      ),
  });
}

/** Makes one, or changes the one that is there. */
export function useSaveKeptText() {
  const api = useApi();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, body }: { id?: string; body: NewKeptText }) =>
      id
        ? unwrap(api.PUT("/api/v1/kept-texts/{id}", { params: { path: { id } }, body }))
        : unwrap(api.POST("/api/v1/kept-texts", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["automations"] }),
  });
}

/** Writes it now, or goes on with one that was paused. */
export function useKeptAgain(id: string) {
  const api = useApi();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (what: "now" | "goOn") => {
      const params = { path: { id } };
      if (what === "now") await unwrap(api.POST("/api/v1/automations/{id}/run", { params }));
      else await unwrap(api.PUT("/api/v1/automations/{id}/paused", { params, body: { paused: false } }));
    },
    onSettled: () => qc.invalidateQueries({ queryKey: ["automations"] }),
  });
}
