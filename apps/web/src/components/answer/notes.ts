import { createContext } from "react";

/** Where the names between double brackets lead (ADR-0218). Null outside of a note: they are words like any others. */
export interface NoteNames {
  /** The file of that name; null when there is none yet, undefined as long as nobody knows. */
  at: (name: string) => string | null | undefined;
  /** Opens it, or offers to write it. */
  follow: (name: string) => void;
}

export const Notes = createContext<NoteNames | null>(null);
