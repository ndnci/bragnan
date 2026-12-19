import {
  IconAt,
  IconApps,
  IconBell,
  IconBrain,
  IconBrandGithub,
  IconBuildingWarehouse,
  IconCalendar,
  IconCloud,
  IconCoins,
  IconCpu,
  IconDatabase,
  IconDevices,
  IconFileImport,
  IconLink,
  IconListSearch,
  IconLock,
  IconMessageCircle,
  IconMail,
  IconMailForward,
  IconMicrophone,
  IconPlugConnected,
  IconRefresh,
  IconServer2,
  IconServerCog,
  IconShieldLock,
  IconSparkles,
  IconUser,
  IconUserCog,
  IconUsers,
  IconWorldWww,
  type Icon,
} from "@tabler/icons-react";

/**
 * Where a section lives: the app has two spaces and no more.
 * - `account` (My Bragnan): you, your assistant and what it is connected to; nobody else is affected;
 * - `admin` (Administration): what applies to everyone on this instance (administrators only).
 */
export type SectionsPanelId = "account" | "admin";

/** The sections of My Bragnan, in three groups. */
export type SectionGroup = "you" | "assistant" | "links";

export interface SettingsTab {
  id: string;
  panel: SectionsPanelId;
  group?: SectionGroup;
  icon: Icon;
  /** Catalog paths whose words make it findable. */
  search: readonly string[];
}

/** Sections, in order. Their ids are used by links, notifications and the agent: they never change. */
export const settingsTabs: SettingsTab[] = [
  {
    id: "general",
    panel: "account",
    group: "you",
    icon: IconUser,
    search: [
      "settings.appearance",
      "settings.theme",
      "settings.themes",
      "settings.language",
      "settings.timezone",
      "settings.displayName",
      "avatar",
    ],
  },
  { id: "security", panel: "account", group: "you", icon: IconLock, search: ["security", "sso"] },
  {
    id: "sessions",
    panel: "account",
    group: "you",
    icon: IconDevices,
    search: ["settings.sessionsIntro", "settings.logout", "settings.revoke", "pairing"],
  },
  { id: "people", panel: "account", group: "you", icon: IconUsers, search: ["people", "workspaces"] },

  {
    id: "agent",
    panel: "account",
    group: "assistant",
    icon: IconSparkles,
    search: ["settings.replayGuide", "onboarding.open"],
  },
  {
    id: "models",
    panel: "account",
    group: "assistant",
    icon: IconCpu,
    search: ["settings.models", "settings.profiles"],
  },
  { id: "voice", panel: "account", group: "assistant", icon: IconMicrophone, search: ["voice"] },
  {
    id: "permissions",
    panel: "account",
    group: "assistant",
    icon: IconShieldLock,
    search: ["settings.permissions"],
  },
  {
    id: "budgets",
    panel: "account",
    group: "assistant",
    icon: IconCoins,
    search: ["settings.budgets", "settings.usage", "settings.prices"],
  },

  {
    id: "notifications",
    panel: "account",
    group: "links",
    icon: IconBell,
    search: ["notificationSettings"],
  },
  { id: "email", panel: "account", group: "links", icon: IconMail, search: ["mail"] },
  { id: "calendars", panel: "account", group: "links", icon: IconCalendar, search: ["calendars"] },
  { id: "addresses", panel: "account", group: "links", icon: IconAt, search: ["addresses.mine"] },
  { id: "chats", panel: "account", group: "links", icon: IconMessageCircle, search: ["chats"] },
  { id: "connections", panel: "account", group: "links", icon: IconLink, search: ["oauth"] },
  { id: "mcp", panel: "account", group: "links", icon: IconPlugConnected, search: ["mcp"] },
  { id: "storage", panel: "account", group: "links", icon: IconDatabase, search: ["files.usage"] },
  { id: "drives", panel: "account", group: "links", icon: IconCloud, search: ["drives"] },
  { id: "github", panel: "account", group: "links", icon: IconBrandGithub, search: ["github"] },
  { id: "import", panel: "account", group: "links", icon: IconFileImport, search: ["agentImports"] },

  {
    id: "instance",
    panel: "admin",
    icon: IconServer2,
    search: ["settings.permissions.instanceTitle", "settings.sandbox"],
  },
  { id: "providers", panel: "admin", icon: IconCpu, search: ["settings.models"] },
  {
    id: "limits",
    panel: "admin",
    icon: IconCoins,
    search: ["settings.budgets", "settings.prices"],
  },
  { id: "voices", panel: "admin", icon: IconMicrophone, search: ["voice.local"] },
  { id: "memory", panel: "admin", icon: IconBrain, search: ["settings.embeddings"] },
  { id: "apps", panel: "admin", icon: IconApps, search: ["apps.policy", "apps.python", "apps.admin"] },
  { id: "githubApp", panel: "admin", icon: IconBrandGithub, search: ["github.admin"] },
  { id: "locations", panel: "admin", icon: IconBuildingWarehouse, search: ["storage"] },
  { id: "outgoing", panel: "admin", icon: IconMailForward, search: ["outgoing"] },
  { id: "domains", panel: "admin", icon: IconWorldWww, search: ["domains"] },
  { id: "addressDomain", panel: "admin", icon: IconAt, search: ["addresses.admin"] },
  { id: "server", panel: "admin", icon: IconServerCog, search: ["server"] },
  { id: "updates", panel: "admin", icon: IconRefresh, search: ["updates"] },
  { id: "members", panel: "admin", icon: IconUserCog, search: ["accounts"] },
  { id: "audit", panel: "admin", icon: IconListSearch, search: ["audit"] },
];

/** The panel a section opens in (unknown sections open My Bragnan). */
export function panelOfSection(id: string): SectionsPanelId {
  return settingsTabs.find((t) => t.id === id)?.panel ?? "account";
}
