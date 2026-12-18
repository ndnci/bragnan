import {
  IconApps,
  IconBell,
  IconBrain,
  IconBuildingWarehouse,
  IconCoins,
  IconCpu,
  IconDatabase,
  IconDevices,
  IconFileImport,
  IconLink,
  IconLock,
  IconMessageCircle,
  IconMail,
  IconMicrophone,
  IconPlugConnected,
  IconRefresh,
  IconServer2,
  IconShieldLock,
  IconSparkles,
  IconUser,
  IconUsers,
  type Icon,
} from "@tabler/icons-react";

/**
 * Where a section lives:
 * - `account`: about you (profile, sign-in, devices, notifications, the people you share with);
 * - `settings`: how your assistant works for you;
 * - `admin`: what applies to everyone on this instance (administrators only).
 */
export type SectionsPanelId = "account" | "settings" | "admin";

/** Sections, in order, with the catalog paths whose words make them findable. */
export const settingsTabs: { id: string; panel: SectionsPanelId; icon: Icon; search: readonly string[] }[] = [
  {
    id: "general",
    panel: "account",
    icon: IconUser,
    search: [
      "settings.appearance",
      "settings.theme",
      "settings.themes",
      "settings.language",
      "settings.timezone",
      "settings.displayName",
    ],
  },
  { id: "security", panel: "account", icon: IconLock, search: ["security", "sso"] },
  {
    id: "sessions",
    panel: "account",
    icon: IconDevices,
    search: ["settings.sessionsIntro", "settings.logout", "settings.revoke", "pairing"],
  },
  { id: "notifications", panel: "account", icon: IconBell, search: ["notificationSettings"] },
  { id: "chats", panel: "account", icon: IconMessageCircle, search: ["chats"] },
  { id: "connections", panel: "account", icon: IconLink, search: ["oauth"] },
  { id: "people", panel: "account", icon: IconUsers, search: ["people"] },

  {
    id: "agent",
    panel: "settings",
    icon: IconSparkles,
    search: ["settings.replayGuide", "onboarding.open"],
  },
  { id: "models", panel: "settings", icon: IconCpu, search: ["settings.models", "settings.profiles"] },
  { id: "voice", panel: "settings", icon: IconMicrophone, search: ["voice"] },
  {
    id: "budgets",
    panel: "settings",
    icon: IconCoins,
    search: ["settings.budgets", "settings.usage", "settings.prices"],
  },
  { id: "permissions", panel: "settings", icon: IconShieldLock, search: ["settings.permissions"] },
  { id: "storage", panel: "settings", icon: IconDatabase, search: ["files.usage"] },
  { id: "email", panel: "settings", icon: IconMail, search: ["mail"] },
  { id: "mcp", panel: "settings", icon: IconPlugConnected, search: ["mcp"] },
  { id: "import", panel: "settings", icon: IconFileImport, search: ["agentImports"] },

  {
    id: "instance",
    panel: "admin",
    icon: IconServer2,
    search: ["settings.permissions.instanceTitle", "settings.sandbox"],
  },
  { id: "memory", panel: "admin", icon: IconBrain, search: ["settings.embeddings"] },
  { id: "apps", panel: "admin", icon: IconApps, search: ["apps.policy", "apps.python", "apps.admin"] },
  { id: "locations", panel: "admin", icon: IconBuildingWarehouse, search: ["storage"] },
  { id: "updates", panel: "admin", icon: IconRefresh, search: ["updates"] },
];

/** The panel a section opens in (unknown sections open Settings). */
export function panelOfSection(id: string): SectionsPanelId {
  return settingsTabs.find((t) => t.id === id)?.panel ?? "settings";
}
