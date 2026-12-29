/** How the home screen is arranged on this phone (ADR-0156): the person's choice for a phone, wherever they made it. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { layoutOf, phoneLayoutOf, SAME, withSphere } from "@bragnan/client/layouts";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";

type Me = Schemas["MeDto"];
type Preferences = Partial<Schemas["Preferences"]>;

/** What the person chose for themselves, and a way to change it: on screen at once. */
export function usePreferences() {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const key = ["me", instance?.id];
  const me = useQuery({ queryKey: key, queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const said: Preferences | undefined = me.data?.user.preferences;
  const save = useMutation({
    mutationFn: (preferences: Preferences) => unwrap(api.PATCH("/api/v1/me", { body: { preferences } })),
    // On screen at once; put back if the instance does not take it.
    onMutate: (change) => {
      const before = qc.getQueryData<Me>(key);
      if (before)
        qc.setQueryData<Me>(key, {
          ...before,
          user: { ...before.user, preferences: { ...before.user.preferences, ...change } },
        });
      return { before };
    },
    onError: (_error, _change, context) => {
      if (context?.before) qc.setQueryData(key, context.before);
    },
    onSettled: () => qc.invalidateQueries({ queryKey: key }),
  });
  return { me: me.data, said, save };
}

export function useLayout() {
  const { me, said, save } = usePreferences();
  const wide = layoutOf(said?.layout, me?.home_layout);
  const layout = phoneLayoutOf(said?.layout_phone, wide);
  return {
    layout,
    sphere: withSphere(layout, said?.sphere),
    preview: said?.hologram ?? true,
    /** What following the wide screen gives; the person chose something else when `own`. */
    followed: phoneLayoutOf(SAME, wide),
    own: (said?.layout_phone ?? SAME) !== SAME,
    /** An older instance has no arrangement to choose. */
    can: said?.layout_phone !== undefined,
    failed: save.isError ? save.error : null,
    choose: (id: string) => save.mutate({ layout_phone: id }),
    showSphere: (on: boolean) => save.mutate({ sphere: on === layout.sphere ? "layout" : on ? "on" : "off" }),
    showPreview: (on: boolean) => save.mutate({ hologram: on }),
  };
}
