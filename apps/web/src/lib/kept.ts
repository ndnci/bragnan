import type { NewKeptText } from "@bragnan/client/kept";
import { unwrap } from "@bragnan/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, automationKeys } from "./api";

/** Under the automations: what changes one of them is read again here too. */
export const keptKeys = {
  all: [...automationKeys.all, "kept"] as const,
  of: (id: string) => [...keptKeys.all, id] as const,
};

/** A text that an automation of the person last wrote (ADR-0307). It waits once nobody looks at it: a window in the background says
 *  so, and the text is asked for again when somebody comes back to it. */
export function useKeptText(id: string | undefined) {
  return useQuery({
    queryKey: keptKeys.of(id ?? ""),
    enabled: !!id,
    retry: false,
    refetchOnWindowFocus: "always",
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/kept-texts/{id}", {
          params: { path: { id: id ?? "" }, query: document.hidden ? { unseen: true } : {} },
        }),
      ),
  });
}

/** Makes one, or changes the one that is there. */
export function useSaveKeptText() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, body }: { id?: string; body: NewKeptText }) =>
      id
        ? unwrap(api.PUT("/api/v1/kept-texts/{id}", { params: { path: { id } }, body }))
        : unwrap(api.POST("/api/v1/kept-texts", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}
