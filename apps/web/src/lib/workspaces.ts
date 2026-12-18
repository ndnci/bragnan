import {
  IconBallFootball,
  IconBook,
  IconBriefcase,
  IconBuilding,
  IconBulb,
  IconCamera,
  IconChartBar,
  IconCode,
  IconCoffee,
  IconFlask,
  IconHeart,
  IconHome,
  IconLeaf,
  IconMusic,
  IconPalette,
  IconPaw,
  IconPlane,
  IconRocket,
  IconSchool,
  IconShoppingCart,
  IconStar,
  IconTool,
  IconUsers,
  IconWorld,
  type Icon,
} from "@tabler/icons-react";
import { useSyncExternalStore } from "react";

/**
 * How workspaces look and which one is open (ADR-0067). The server accepts the same symbols and
 * colours (`crates/identity/src/workspace.rs`).
 */
export const SYMBOLS: Record<string, Icon> = {
  home: IconHome,
  briefcase: IconBriefcase,
  users: IconUsers,
  heart: IconHeart,
  star: IconStar,
  rocket: IconRocket,
  book: IconBook,
  code: IconCode,
  palette: IconPalette,
  music: IconMusic,
  camera: IconCamera,
  plane: IconPlane,
  leaf: IconLeaf,
  coffee: IconCoffee,
  school: IconSchool,
  building: IconBuilding,
  flask: IconFlask,
  "chart-bar": IconChartBar,
  bulb: IconBulb,
  paw: IconPaw,
  "ball-football": IconBallFootball,
  tool: IconTool,
  "shopping-cart": IconShoppingCart,
  world: IconWorld,
};

/** Colours of a symbol or a letter; Mantine's light variants suit both themes. */
export const COLORS = [
  "gray",
  "red",
  "orange",
  "yellow",
  "green",
  "teal",
  "blue",
  "indigo",
  "violet",
  "pink",
] as const;

export interface WorkspaceLook {
  id: string;
  kind: string;
  name: string;
  role: string;
  default_name: boolean;
  icon: { symbol?: string | null; color?: string | null; picture_url?: string | null };
}

/** The colour a workspace's symbol or letter takes (gray when none was chosen). */
export function colorOf(icon: WorkspaceLook["icon"]): (typeof COLORS)[number] {
  return (COLORS as readonly string[]).includes(icon.color ?? "")
    ? (icon.color as (typeof COLORS)[number])
    : "gray";
}

/**
 * The name to show: a personal workspace that kept the name it was created with shows the word in
 * the reader's language (`personal`); any other shows its own name.
 */
export function workspaceLabel(w: Pick<WorkspaceLook, "kind" | "name" | "default_name">, personal: string) {
  return w.kind === "personal" && w.default_name ? personal : w.name;
}

/** Whether the person may rename the workspace and change its icon. */
export function canManage(w: Pick<WorkspaceLook, "role">): boolean {
  return w.role === "owner" || w.role === "admin";
}

/** The open workspace: the one chosen on this device when it still exists, else the personal one. */
export function pickWorkspace<W extends Pick<WorkspaceLook, "id" | "kind">>(
  workspaces: readonly W[],
  chosen: string | null,
): W | undefined {
  return (
    workspaces.find((w) => w.id === chosen) ?? workspaces.find((w) => w.kind === "personal") ?? workspaces[0]
  );
}

const KEY = "bragnan.workspace";
const listeners = new Set<() => void>();

function read(): string | null {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
}

/** Opens a workspace on this device. */
export function chooseWorkspace(id: string) {
  try {
    localStorage.setItem(KEY, id);
  } catch {
    /* storage unavailable: the choice lasts until the page is left */
  }
  for (const l of listeners) l();
}

/** The id of the workspace chosen on this device, if any. */
export function useChosenWorkspace(): string | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    read,
    () => null,
  );
}
