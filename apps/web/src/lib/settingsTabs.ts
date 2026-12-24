import {
  IconApi,
  IconAt,
  IconApps,
  IconBell,
  IconBrain,
  IconBrandGithub,
  IconBrandTelegram,
  IconBuildingWarehouse,
  IconCalendar,
  IconCloud,
  IconCoins,
  IconCpu,
  IconCpu2,
  IconCreditCard,
  IconDatabase,
  IconDevices,
  IconFileImport,
  IconFlask,
  IconGauge,
  IconId,
  IconLifebuoy,
  IconLink,
  IconListSearch,
  IconLock,
  IconMessageCircle,
  IconMail,
  IconMailForward,
  IconMicrophone,
  IconPlugConnected,
  IconRefresh,
  IconRobot,
  IconServer2,
  IconActivityHeartbeat,
  IconServerCog,
  IconShieldCheck,
  IconShieldLock,
  IconSparkles,
  IconTargetArrow,
  IconTool,
  IconTopologyStar3,
  IconUser,
  IconUserCog,
  IconUserShield,
  IconUsers,
  IconWorldWww,
  type Icon,
} from "@tabler/icons-react";

import type { Capability } from "./capabilities";

/**
 * Where a section lives: the app has two spaces and no more.
 * - `account` (My Bragnan): you, your assistant and what it is connected to; nobody else is affected;
 * - `admin` (Administration): what applies to everyone on this instance (administrators only).
 */
export type SectionsPanelId = "account" | "admin";

/** The groups of sections: three in My Bragnan, then five in Administration. */
export type SectionGroup =
  "you" | "assistant" | "links" | "accounts" | "intelligence" | "integrations" | "addresses" | "server";

export interface SettingsTab {
  id: string;
  panel: SectionsPanelId;
  /** The capability of a section of Administration (ADR-0096): who lacks it does not see it. */
  needs?: Capability;
  /** What adding something to a section of My Bragnan asks of the role; what is there is shown. */
  uses?: Capability;
  group: SectionGroup;
  /** Only on an instance that a hosting service runs, when that service tells the subscription (ADR-0148). */
  hosted?: true;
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
      "settings.firstName",
      "settings.lastName",
      "cards.keep",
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
  { id: "support", panel: "account", group: "you", icon: IconLifebuoy, search: ["support"] },

  {
    id: "agent",
    panel: "account",
    group: "assistant",
    icon: IconSparkles,
    search: [
      "settings.replayGuide",
      "onboarding.open",
      "skills.learning.setting",
      "memory.filing",
      "corrections",
    ],
  },
  {
    id: "models",
    panel: "account",
    uses: "own_models",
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
    id: "workshop",
    panel: "account",
    uses: "workshop",
    group: "assistant",
    icon: IconTool,
    search: ["workshop"],
  },
  {
    id: "training",
    panel: "account",
    uses: "workshop",
    group: "assistant",
    icon: IconTargetArrow,
    search: ["training"],
  },

  {
    id: "notifications",
    panel: "account",
    group: "links",
    icon: IconBell,
    search: ["notificationSettings"],
  },
  { id: "email", panel: "account", uses: "connect", group: "links", icon: IconMail, search: ["mail"] },
  {
    id: "calendars",
    panel: "account",
    uses: "connect",
    group: "links",
    icon: IconCalendar,
    search: ["calendars"],
  },
  {
    id: "addresses",
    panel: "account",
    uses: "connect",
    group: "links",
    icon: IconAt,
    search: ["addresses.mine"],
  },
  {
    id: "chats",
    panel: "account",
    uses: "connect",
    group: "links",
    icon: IconMessageCircle,
    search: ["chats"],
  },
  { id: "connections", panel: "account", uses: "connect", group: "links", icon: IconLink, search: ["oauth"] },
  { id: "apis", panel: "account", uses: "connect", group: "links", icon: IconApi, search: ["apis"] },
  { id: "mcp", panel: "account", uses: "connect", group: "links", icon: IconPlugConnected, search: ["mcp"] },
  { id: "storage", panel: "account", group: "links", icon: IconDatabase, search: ["files.usage"] },
  { id: "drives", panel: "account", uses: "connect", group: "links", icon: IconCloud, search: ["drives"] },
  {
    id: "github",
    panel: "account",
    uses: "connect",
    group: "links",
    icon: IconBrandGithub,
    search: ["github"],
  },
  {
    id: "import",
    panel: "account",
    uses: "write",
    group: "links",
    icon: IconFileImport,
    search: ["agentImports"],
  },

  {
    id: "members",
    panel: "admin",
    needs: "people",
    group: "accounts",
    icon: IconUserCog,
    search: ["accounts"],
  },
  {
    id: "subscription",
    panel: "admin",
    needs: "owners",
    group: "accounts",
    hosted: true,
    icon: IconCreditCard,
    search: ["subscription"],
  },
  { id: "roles", panel: "admin", needs: "roles", group: "accounts", icon: IconUserShield, search: ["roles"] },
  {
    id: "autonomy",
    panel: "admin",
    needs: "features",
    group: "accounts",
    icon: IconRobot,
    search: ["autonomy"],
  },
  {
    id: "instance",
    panel: "admin",
    needs: "features",
    group: "accounts",
    icon: IconServer2,
    search: ["settings.permissions.instanceTitle", "settings.sandbox"],
  },
  {
    id: "signOn",
    panel: "admin",
    needs: "server",
    group: "accounts",
    icon: IconId,
    search: ["options.signOn", "options.units.oidc"],
  },
  { id: "audit", panel: "admin", needs: "audit", group: "accounts", icon: IconListSearch, search: ["audit"] },

  {
    id: "providers",
    panel: "admin",
    needs: "models",
    group: "intelligence",
    icon: IconCpu,
    search: [
      "settings.models",
      "options.models",
      "options.units.model_retries",
      "options.units.model_failover",
      "options.units.learning",
      "options.units.topics",
    ],
  },
  {
    id: "limits",
    panel: "admin",
    needs: "limits",
    group: "intelligence",
    icon: IconCoins,
    search: ["settings.budgets", "settings.prices"],
  },
  {
    id: "localModels",
    panel: "admin",
    needs: "models",
    group: "intelligence",
    icon: IconCpu2,
    search: ["settings.localModels"],
  },
  {
    id: "voices",
    panel: "admin",
    needs: "models",
    group: "intelligence",
    icon: IconMicrophone,
    search: ["voice.local"],
  },
  {
    id: "memory",
    panel: "admin",
    needs: "models",
    group: "intelligence",
    icon: IconBrain,
    search: ["settings.embeddings"],
  },

  {
    id: "apps",
    panel: "admin",
    needs: "apps",
    group: "integrations",
    icon: IconApps,
    search: ["apps.policy", "apps.python", "apps.admin"],
  },
  { id: "kits", panel: "admin", needs: "features", group: "integrations", icon: IconFlask, search: ["kits"] },
  {
    id: "services",
    panel: "admin",
    needs: "connections",
    group: "integrations",
    icon: IconTopologyStar3,
    search: [
      "options.services",
      "options.units.google",
      "options.units.microsoft",
      "options.units.dropbox",
      "options.units.web_search",
    ],
  },
  {
    id: "chatApps",
    panel: "admin",
    needs: "connections",
    group: "integrations",
    icon: IconBrandTelegram,
    search: [
      "options.chatApps",
      "options.units.telegram",
      "options.units.whatsapp",
      "options.units.mobile_push",
    ],
  },
  {
    id: "githubApp",
    panel: "admin",
    needs: "connections",
    group: "integrations",
    icon: IconBrandGithub,
    search: ["github.admin"],
  },

  {
    id: "domains",
    panel: "admin",
    needs: "connections",
    group: "addresses",
    icon: IconWorldWww,
    search: ["domains"],
  },
  {
    id: "addressDomain",
    panel: "admin",
    needs: "connections",
    group: "addresses",
    icon: IconAt,
    search: ["addresses.admin"],
  },
  {
    id: "outgoing",
    panel: "admin",
    needs: "connections",
    group: "addresses",
    icon: IconMailForward,
    search: ["outgoing"],
  },

  { id: "server", panel: "admin", needs: "server", group: "server", icon: IconServerCog, search: ["server"] },
  {
    id: "work",
    panel: "admin",
    needs: "server",
    group: "server",
    icon: IconActivityHeartbeat,
    search: ["work"],
  },
  {
    id: "locations",
    panel: "admin",
    needs: "server",
    group: "server",
    icon: IconBuildingWarehouse,
    search: ["storage"],
  },
  {
    id: "retention",
    panel: "admin",
    needs: "server",
    group: "server",
    icon: IconGauge,
    search: [
      "options.retention",
      "options.units.max_upload",
      "options.units.storage_quota",
      "options.units.trash",
      "options.units.usage_detail",
      "options.units.session",
      "options.units.device",
      "options.units.api_rate",
      "options.units.push_contact",
    ],
  },
  {
    id: "network",
    panel: "admin",
    needs: "server",
    group: "server",
    icon: IconShieldCheck,
    search: [
      "options.network",
      "options.units.private_mail",
      "options.units.private_calendars",
      "options.units.private_apis",
      "options.units.private_mcp",
      "options.units.private_vaults",
      "options.units.private_ssh",
      "options.units.app_registries",
      "options.units.app_publishers",
      "options.units.trusted_proxies",
    ],
  },
  {
    id: "updates",
    panel: "admin",
    needs: "server",
    group: "server",
    icon: IconRefresh,
    search: [
      "updates",
      "options.units.update_channel",
      "options.units.auto_updates",
      "options.units.install_count",
    ],
  },
];

/** The panel a section opens in (unknown sections open My Bragnan). */
export function panelOfSection(id: string): SectionsPanelId {
  return settingsTabs.find((t) => t.id === id)?.panel ?? "account";
}
