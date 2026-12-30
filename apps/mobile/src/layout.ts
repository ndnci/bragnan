/** How the home screen is arranged on this phone (ADR-0156): the person's choice for a phone, wherever they made it. */
import { useEffect } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  layoutOf,
  phoneLayoutOf,
  SAME,
  settingsOf,
  withSphere,
  type OwnLayout,
} from "@bragnan/client/layouts";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { keepFirstPage, useChoices } from "@/phone";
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

/** The page that opens first (ADR-0260), by its id; empty for the home screen. An older instance has no such choice. */
export function useFirstPage() {
  const { said, save } = usePreferences();
  return {
    first: said?.first_page ?? "",
    /** The instance said what the person chose. */
    known: !!said,
    can: said?.first_page !== undefined,
    failed: save.error,
    choose: (first_page: string) => save.mutate({ first_page }),
  };
}

/** Remembers on this phone whether a page opens first, for the next time the app opens. */
export function useFirstPageKept() {
  const { instance } = useApp();
  const { first, known } = useFirstPage();
  const kept = useChoices()?.firstPages;
  const id = instance?.id;
  const wrong = !!id && known && !!kept && kept.includes(id) !== !!first;
  useEffect(() => {
    if (wrong) void keepFirstPage(id, !!first);
  }, [wrong, id, first]);
}

const NONE: readonly OwnLayout[] = [];

/** Keeping, changing and deleting those the person makes (ADR-0259). */
export function useOwnLayouts() {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const again = () => qc.invalidateQueries({ queryKey: ["me", instance?.id] });
  const keep = useMutation({
    mutationFn: async ({ id, ...body }: { id?: string; name: string; settings: string }) => {
      const one = id
        ? await unwrap(api.PUT("/api/v1/me/layouts/{id}", { params: { path: { id } }, body }))
        : await unwrap(api.POST("/api/v1/me/layouts", { body }));
      // Known before it is chosen: the screen never shows another one meanwhile.
      await again();
      return one;
    },
  });
  const forget = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/me/layouts/{id}", { params: { path: { id } } })),
    onSuccess: again,
  });
  return { keep, forget };
}

export function useLayout() {
  const { me, said, save } = usePreferences();
  // An older instance has none.
  const mine: readonly OwnLayout[] = me?.layouts ?? NONE;
  const wide = layoutOf(said?.layout, me?.home_layout, mine);
  const layout = phoneLayoutOf(said?.layout_phone, wide, mine);
  return {
    layout,
    /** What it is made of (ADR-0259). */
    made: settingsOf(layout),
    /** Those the person made; an older instance keeps none. */
    mine,
    canMake: me?.layouts !== undefined,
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
