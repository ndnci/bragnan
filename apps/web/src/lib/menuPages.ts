import {
  IconApi,
  IconApps,
  IconBell,
  IconCloud,
  IconCpu,
  IconGauge,
  IconHistory,
  IconLink,
  IconLock,
  IconServerCog,
  IconTool,
  IconTopologyStar3,
  IconUser,
  IconUsers,
  IconWorldWww,
  type Icon,
} from "@tabler/icons-react";
import type { SectionsPanelId, SettingsTab } from "./settingsTabs";

/** The groups of the menus: five in My Bragnan, then five in Administration. */
export type MenuGroup =
  | "you"
  | "assistant"
  | "links"
  | "data"
  | "help"
  | "accounts"
  | "rules"
  | "intelligence"
  | "integrations"
  | "server";

/**
 * An entry of a menu (ADR-0238): one section, or several that go together and are then its sub-pages. A section keeps
 * its own address whatever the entry it is in: moving one here breaks no link.
 */
export interface MenuPage {
  id: string;
  panel: SectionsPanelId;
  group: MenuGroup;
  /** With several sections: its own mark. Its name is `settings.pages.<id>`. */
  icon?: Icon;
  sections: readonly string[];
}

export const menuPages: readonly MenuPage[] = [
  { id: "profile", panel: "account", group: "you", icon: IconUser, sections: ["general", "home"] },
  { id: "security", panel: "account", group: "you", icon: IconLock, sections: ["security", "sessions"] },
  { id: "people", panel: "account", group: "you", sections: ["people"] },
  { id: "offered", panel: "account", group: "you", sections: ["offered"] },

  { id: "agent", panel: "account", group: "assistant", sections: ["agent"] },
  { id: "brief", panel: "account", group: "assistant", sections: ["brief"] },
  { id: "models", panel: "account", group: "assistant", icon: IconCpu, sections: ["models", "voice"] },
  { id: "permissions", panel: "account", group: "assistant", sections: ["permissions"] },
  { id: "budgets", panel: "account", group: "assistant", sections: ["budgets"] },
  {
    id: "workshop",
    panel: "account",
    group: "assistant",
    icon: IconTool,
    sections: ["workshop", "training"],
  },

  {
    id: "mine",
    panel: "account",
    group: "links",
    icon: IconLink,
    sections: [
      "overview",
      "email",
      "addresses",
      "calendars",
      "contacts",
      "github",
      "bank",
      "healthData",
      "connections",
    ],
  },
  {
    id: "notifications",
    panel: "account",
    group: "links",
    icon: IconBell,
    sections: ["notifications", "chats"],
  },
  { id: "computers", panel: "account", group: "links", sections: ["computers"] },
  { id: "apis", panel: "account", group: "links", icon: IconApi, sections: ["apis", "mcp"] },
  { id: "waysOut", panel: "account", group: "links", sections: ["waysOut"] },

  { id: "storage", panel: "account", group: "data", icon: IconCloud, sections: ["storage", "drives"] },
  { id: "import", panel: "account", group: "data", icon: IconHistory, sections: ["import", "backups"] },
  { id: "support", panel: "account", group: "help", sections: ["support"] },

  {
    id: "members",
    panel: "admin",
    group: "accounts",
    icon: IconUsers,
    sections: ["members", "roles", "signInProtection", "signOn", "directory"],
  },
  { id: "subscription", panel: "admin", group: "accounts", sections: ["subscription"] },
  { id: "audit", panel: "admin", group: "accounts", sections: ["audit"] },
  { id: "features", panel: "admin", group: "rules", sections: ["features"] },
  { id: "autonomy", panel: "admin", group: "rules", sections: ["autonomy"] },
  { id: "limits", panel: "admin", group: "rules", icon: IconGauge, sections: ["limits", "retention"] },
  {
    id: "intelligence",
    panel: "admin",
    group: "intelligence",
    icon: IconCpu,
    sections: ["providers", "localModels", "voices", "memory"],
  },
  { id: "apps", panel: "admin", group: "integrations", icon: IconApps, sections: ["apps", "kits"] },
  {
    id: "services",
    panel: "admin",
    group: "integrations",
    icon: IconTopologyStar3,
    sections: ["services", "chatApps", "githubApp"],
  },
  {
    id: "domains",
    panel: "admin",
    group: "integrations",
    icon: IconWorldWww,
    sections: ["domains", "addressDomain", "outgoing"],
  },
  { id: "instance", panel: "admin", group: "server", sections: ["instance"] },
  {
    id: "server",
    panel: "admin",
    group: "server",
    icon: IconServerCog,
    sections: ["server", "work", "locations", "network", "sharedWaysOut", "terminal"],
  },
  { id: "updates", panel: "admin", group: "server", sections: ["updates"] },
];

/** The entry a section is in. */
export const pageOf = (section: string): MenuPage | undefined =>
  menuPages.find((p) => p.sections.includes(section));

/** An entry with the sections there are in it for somebody: never an empty one. */
export interface MenuEntry extends MenuPage {
  tabs: SettingsTab[];
}

/** The menu of a space, from the sections somebody sees. */
export function menuOf(panel: SectionsPanelId, sections: readonly SettingsTab[]): MenuEntry[] {
  return menuPages
    .filter((p) => p.panel === panel)
    .map((p) => ({ ...p, tabs: p.sections.flatMap((id) => sections.find((s) => s.id === id) ?? []) }))
    .filter((p) => p.tabs.length > 0);
}

/** What an entry is called and drawn with: with one section left in it, it is that section. */
export function faceOf(entry: MenuEntry): { icon: Icon; label: `pages.${string}` | `tabs.${string}` } {
  const [only, more] = entry.tabs;
  return more || !only
    ? { icon: entry.icon ?? only!.icon, label: `pages.${entry.id}` }
    : { icon: only.icon, label: `tabs.${only.id}` };
}
