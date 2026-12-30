/** The colours of the interface (ADR-0258), for the web and the phone: what `contracts/accents.json` lists, which one a
 * person has, and what it is on a light and on a dark page. */

import contract from "../../../contracts/accents.json";
import { OF_THE_INSTANCE } from "./layouts";

export interface Accent {
  id: string;
  hue: number;
  chroma: number;
  /** From the palest to the darkest. */
  shades: readonly string[];
}

export const ACCENTS: readonly Accent[] = contract.accents;

/** The colour on screen, from what the person chose and what the instance starts with. */
export function accentOf(chosen: string | undefined, instance?: string): Accent {
  const id = !chosen || chosen === OF_THE_INSTANCE ? instance : chosen;
  // One from a later version of the server: the usual one.
  return ACCENTS.find((a) => a.id === id) ?? ACCENTS[0]!;
}

/** What is written, underlined or filled with it on the pages of this theme. */
export const accentOn = (accent: Accent, theme: "light" | "dark") =>
  accent.shades[theme === "light" ? 7 : 3]!;

/** What turns the violet of the sphere into it (`@bragnan/presence/tint`): nothing for the violet itself. */
export const tintOf = (accent: Accent) => (accent === ACCENTS[0] ? null : accent);
