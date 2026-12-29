import { pathOf, type Route, type SectionRoute } from "./routes";
import type { SectionsPanelId } from "./settingsTabs";
import { useUi } from "./store";

// On a phone, My Bragnan and Administration open on the list of their sections, then one section takes the
// whole window. The list is the address of the space itself, `/account` and `/admin`.

/** The section that was opened from the list: going back to the list is then going back in the history. */
let opened: string | null = null;
/** The section last seen on a phone, by space: the list shows where one was. */
const seen: Partial<Record<SectionsPanelId, string>> = {};
export const lastSeen = (panel: SectionsPanelId): string | undefined => seen[panel];

export function openFromList(panel: SectionsPanelId, section: string) {
  const to: SectionRoute = { panel, section };
  opened = pathOf(to);
  seen[panel] = section;
  useUi.getState().go(to);
}

/** Whether what is on screen was opened from the list. */
export const cameFromList = (route: Route) => opened !== null && opened === pathOf(route);

/** Back to the list, from a section or from a view inside it. */
export function toList(panel: SectionsPanelId, section: string) {
  const { route, go } = useUi.getState();
  const back = cameFromList(route);
  opened = null;
  seen[panel] = section;
  if (back) window.history.back();
  else go({ panel, section, list: true }, { replace: true });
}
