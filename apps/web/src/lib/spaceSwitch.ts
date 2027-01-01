import type { WorkspaceLook } from "./workspaces";

/** How many spaces the list shows before anything is typed. */
export const FIRST_SPACES = 5;

/**
 * What the list of the spaces shows. Before anything is typed, the first ones, and the one that is open among them,
 * wherever its name puts it. While somebody types, what the server found, and the personal space by the word the
 * reader sees: the server knows it by the name it was made with.
 */
export function spacesToShow({
  found,
  all,
  current,
  typed,
  label,
}: {
  found: readonly WorkspaceLook[];
  all: readonly WorkspaceLook[];
  current: WorkspaceLook;
  typed: string;
  label: (w: WorkspaceLook) => string;
}): WorkspaceLook[] {
  if (!typed) {
    if (found.length === 0 || found.some((w) => w.id === current.id)) return [...found];
    return [...found.slice(0, FIRST_SPACES - 1), current];
  }
  const words = typed.toLocaleLowerCase();
  const renamed = all.filter((w) => w.default_name && label(w).toLocaleLowerCase().includes(words));
  return [...renamed, ...found.filter((w) => !w.default_name)];
}
