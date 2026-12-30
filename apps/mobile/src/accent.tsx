/** The colour of the interface (ADR-0258): the one the person chose, wherever they chose it. */
import { createContext, use, useEffect, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { ACCENTS, accentOf, tintOf, type Accent } from "@bragnan/client/accents";
import { layoutOf, OF_THE_INSTANCE, phoneLayoutOf } from "@bragnan/client/layouts";
import { unwrap } from "@bragnan/sdk";
import { usePreferences } from "@/layout";
import { choose, useChoices } from "@/phone";
import { useApp } from "@/state";

const Shown = createContext<Accent>(ACCENTS[0]!);

export const useAccent = () => use(Shown);
/** The same, for what draws the sphere: nothing for the violet it is made of. */
export const useTint = () => tintOf(use(Shown));

export function Accented({ children }: { children: ReactNode }) {
  const { api, instance, demo } = useApp();
  const me = useQuery({
    queryKey: ["me", instance?.id],
    queryFn: () => unwrap(api!.GET("/api/v1/me")),
    enabled: !!api,
  }).data;
  const last = useChoices()?.accent;
  // The arrangement on screen may have a colour of its own (ADR-0259).
  const { accent, layout, layout_phone: small } = me?.user.preferences ?? {};
  const own = phoneLayoutOf(small, layoutOf(layout, me?.home_layout, me?.layouts), me?.layouts).made?.colour;
  const known = me && accentOf(own === undefined || own === "mine" ? accent : own, me.accent).id;
  const keep = known && !demo && last !== undefined && known !== last ? known : null;
  useEffect(() => {
    if (keep) void choose({ accent: keep });
  }, [keep]);
  return <Shown value={accentOf(known ?? last)}>{children}</Shown>;
}

/** What the person chose, and choosing: on screen at once. */
export function useAccentChoice() {
  const { me, said, save } = usePreferences();
  const instance = accentOf(me?.accent);
  return {
    accent: accentOf(said?.accent, me?.accent),
    /** What who chooses nothing has. */
    instance,
    follows: !said?.accent || said.accent === OF_THE_INSTANCE,
    /** An older instance has no colour to choose. */
    can: said?.accent !== undefined,
    failed: save.isError ? save.error : null,
    choose: (accent: string) => save.mutate({ accent }),
    follow: () => save.mutate({ accent: OF_THE_INSTANCE }),
  };
}
