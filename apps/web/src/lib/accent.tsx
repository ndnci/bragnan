"use client";

import { createContext, use, useEffect, useRef } from "react";
import { ACCENTS, accentOf, tintOf, type Accent } from "@bragnan/client/accents";
import { useKnownAccent } from "./api";
import { ACCENT_COOKIE, accentVars } from "./accentVars";

const Shown = createContext<Accent>(ACCENTS[0]!);

/** The colour of the interface on screen (ADR-0258). */
export const useAccent = () => use(Shown);
/** The same, for what draws the sphere: nothing for the violet it is made of. */
export const useTint = () => tintOf(use(Shown));

/** The page in the colour of the person who is signed in. `first`: the one this browser had, which the server read. */
export function Accented({
  first,
  children,
}: {
  first?: string;
  children: (accent: Accent) => React.ReactNode;
}) {
  const known = useKnownAccent();
  const accent = accentOf(known ?? first);
  const before = useRef(first);
  useEffect(() => {
    if (!known || known === before.current) return;
    before.current = known;
    // Read by the server, so that the next page is of this colour from the start (app/layout.tsx).
    document.cookie = `${ACCENT_COOKIE}=${known}; Path=/; Max-Age=31536000; SameSite=Lax`;
    for (const [name, value] of Object.entries(accentVars(accentOf(known))))
      document.documentElement.style.setProperty(name, value);
  }, [known]);
  return <Shown value={accent}>{children(accent)}</Shown>;
}
