import {
  IconBell,
  IconBrain,
  IconCoins,
  IconCpu,
  IconDatabase,
  IconDevices,
  IconLock,
  IconShieldLock,
  IconSparkles,
  IconUser,
  IconUsers,
  type Icon,
} from "@tabler/icons-react";

/** Settings sections, in order, with the catalog paths whose words make them findable. */
export const settingsTabs: { id: string; icon: Icon; search: readonly string[] }[] = [
  {
    id: "general",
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
  { id: "agent", icon: IconSparkles, search: ["settings.agentName", "settings.replayGuide"] },
  { id: "models", icon: IconCpu, search: ["settings.models", "settings.profiles"] },
  { id: "budgets", icon: IconCoins, search: ["settings.budgets", "settings.usage", "settings.prices"] },
  { id: "memory", icon: IconBrain, search: ["settings.embeddings"] },
  { id: "people", icon: IconUsers, search: ["people"] },
  { id: "storage", icon: IconDatabase, search: ["storage"] },
  { id: "notifications", icon: IconBell, search: ["notificationSettings"] },
  { id: "permissions", icon: IconShieldLock, search: ["settings.permissions"] },
  { id: "security", icon: IconLock, search: ["security", "sso"] },
  {
    id: "sessions",
    icon: IconDevices,
    search: ["settings.sessionsIntro", "settings.logout", "settings.revoke"],
  },
];
