import type { InstanceSetting, InstanceSettingField } from "./api";

/** The units each card shows; a unit the server knows and the app does not is left out. */
export const OPTION_CARDS = {
  services: [
    "google",
    "microsoft",
    "dropbox",
    "web_search",
    "papers",
    "places",
    "together",
    "tuning_localai",
    "traces",
  ],
  signOn: ["oidc", "saml", "ldap"],
  signInProtection: ["sign_in_tries", "robot_check"],
  terminal: ["server_terminal_code"],
  chatApps: [
    "telegram",
    "whatsapp",
    "discord",
    "slack",
    "mattermost",
    "rocket_chat",
    "zulip",
    "matrix",
    "teams",
    "google_chat",
    "messenger",
    "line",
    "viber",
    "sms",
    "signal",
    "irc",
    "xmpp",
    "nextcloud_talk",
    "zalo",
    "feishu",
    "wecom",
    "dingtalk",
    "ntfy",
    "gotify",
    "pushover",
    "webhooks",
    "mobile_push",
  ],
  retention: [
    "max_upload",
    "storage_quota",
    "trash",
    "usage_detail",
    "session",
    "device",
    "api_rate",
    "push_contact",
  ],
  private: [
    "private_mail",
    "private_calendars",
    "private_apis",
    "private_mcp",
    "private_vaults",
    "private_ssh",
  ],
  trusted: ["app_registries", "app_publishers"],
  videos: ["video_sites"],
  proxies: ["trusted_proxies"],
  updates: ["update_channel", "auto_updates"],
  installCount: ["install_count"],
  backups: ["backups"],
  home: ["home_layout", "instance_accent"],
  found: ["people_found"],
  wake: ["wake_phrase"],
  dictation: ["dictation"],
  // Shown by FeaturesSettings, with every other feature that is on or off.
  features: [
    "feature_requests_together",
    "feature_openai_api",
    "feature_scim",
    "feature_answer_links",
    "feature_offline_copies",
    "feature_chats",
    "feature_public_apps",
    "feature_public_pages",
    "feature_space_threads",
    "feature_group_spaces",
    "feature_morning_brief",
    "feature_read_scans",
    "feature_kept_folders",
    "feature_memory_reread",
    "feature_memory_tidy",
    "feature_contacts",
    "feature_bank_accounts",
    "feature_health_data",
    "feature_drives",
    "feature_edit_messages",
    "feature_thoughts",
    "feature_self_check",
    "feature_fast",
    "feature_accept_all",
    "feature_advice",
    "feature_compare_models",
    "feature_office_files",
    "feature_outside_media",
    "feature_page_embeds",
    "feature_link_previews",
    "feature_import_assistant",
    "feature_tables",
    "feature_pages",
    "feature_kept_texts",
    "feature_home",
    "feature_weather",
    "feature_news",
    "feature_currency_rates",
    "feature_maps",
    "feature_tasks_alone",
    "feature_automation_care",
    "feature_tested_code",
    "feature_goals",
    "feature_linked_notes",
    "feature_write_together",
    "feature_packs",
    "feature_demonstrations",
    "feature_local_models",
    "feature_science_kits",
    "feature_training",
    "feature_github",
    "feature_mcp_screens",
    "feature_interpreter",
    "feature_live_talk",
    "feature_talk_sight",
    "feature_phone_calls",
    "feature_join_calls",
    "feature_recordings",
    "feature_your_browser",
    "feature_computers",
    "feature_ways_out",
    "feature_coding_agents",
    "feature_outside_agents",
    "feature_virtual_cards",
    "feature_single_sign_on",
    "feature_custom_roles",
    "feature_server_terminal",
    "feature_your_phone",
    "feature_phone_widgets",
    "feature_security_check",
    "feature_second_opinion",
    "feature_own_checks",
    "feature_traps",
    "feature_trap_reader",
  ],
  // Shown by SandboxLimits, SandboxBrowsers and SandboxMachines, with what the server recommends.
  sandbox: [
    "browser_engine",
    "helpers_browser",
    "own_browser",
    "sandbox_machines",
    "browser_camouflage",
    "sandbox_programs",
    "sandbox_workshops",
    "sandbox_builds",
  ],
  models: [
    "model_retries",
    "model_failover",
    "topics",
    "private_hours",
    "private_listed",
    "learning",
    "memory_by_itself",
  ],
  requests: ["request_limits", "research", "go_on_alone", "compaction", "thinking"],
} as const;

export type OptionCardId = keyof typeof OPTION_CARDS;

/** A number that is an hour of the day: chosen in a list, written as the language writes hours. */
export const isHour = (unit: string, field: string) => unit === "auto_updates" && field === "hour";

/** What a number counts: how it is written. */
export const AMOUNTS: Record<string, "mb" | "days" | "hours" | "perMinute" | "times"> = {
  max_upload: "mb",
  storage_quota: "mb",
  trash: "days",
  usage_detail: "days",
  session: "hours",
  device: "days",
  api_rate: "perMinute",
  model_retries: "times",
};

/** Where to register Bragnan at the service, and the page that explains it all. */
export const SERVICES: Record<
  string,
  {
    console?: string;
    guide: `docs/${string}`;
    /** The app this opens in, when it is one people have on their phone: a code to scan is shown too. */
    onPhone?: string;
  }
> = {
  google: {
    console: "https://console.cloud.google.com/apis/credentials",
    guide: "docs/operations/oauth#google",
  },
  microsoft: {
    console: "https://entra.microsoft.com/",
    guide: "docs/operations/oauth#microsoft-outlook-com-microsoft-365",
  },
  dropbox: { console: "https://www.dropbox.com/developers/apps", guide: "docs/operations/drives#dropbox" },
  oidc: { guide: "docs/operations/single-sign-on" },
  saml: { guide: "docs/operations/company-directory#saml" },
  ldap: { guide: "docs/operations/company-directory#ldap" },
  own_browser: { guide: "docs/operations/sandbox#your-own-browser" },
  sandbox_machines: { guide: "docs/operations/sandbox-machines" },
  telegram: {
    console: "https://t.me/BotFather",
    guide: "docs/operations/chat-apps#telegram",
    onPhone: "Telegram",
  },
  whatsapp: {
    console: "https://developers.facebook.com/apps/",
    guide: "docs/operations/chat-apps#whatsapp-cloud-api",
  },
  discord: {
    console: "https://discord.com/developers/applications",
    guide: "docs/operations/chat-apps#discord",
  },
  slack: { console: "https://api.slack.com/apps", guide: "docs/operations/chat-apps#slack" },
  mattermost: { guide: "docs/operations/chat-apps#mattermost" },
  rocket_chat: { guide: "docs/operations/chat-apps#rocket-chat" },
  zulip: { guide: "docs/operations/chat-apps#zulip" },
  matrix: { guide: "docs/operations/chat-apps#matrix" },
  teams: {
    console: "https://dev.teams.microsoft.com/tools",
    guide: "docs/operations/chat-apps#microsoft-teams",
  },
  google_chat: {
    console: "https://console.cloud.google.com/apis/api/chat.googleapis.com",
    guide: "docs/operations/chat-apps#google-chat",
  },
  messenger: {
    console: "https://developers.facebook.com/apps/",
    guide: "docs/operations/chat-apps#messenger",
  },
  line: { console: "https://developers.line.biz/console/", guide: "docs/operations/chat-apps#line" },
  viber: { console: "https://partners.viber.com/", guide: "docs/operations/chat-apps#viber" },
  sms: { console: "https://console.twilio.com/", guide: "docs/operations/chat-apps#sms-twilio" },
  signal: { console: "https://signal.org/download/", guide: "docs/operations/chat-apps#signal" },
  irc: { console: "https://libera.chat/guides/registration", guide: "docs/operations/chat-apps#irc" },
  xmpp: { console: "https://providers.xmpp.net/", guide: "docs/operations/chat-apps#xmpp" },
  nextcloud_talk: {
    console: "https://nextcloud-talk.readthedocs.io/en/latest/bots/",
    guide: "docs/operations/chat-apps#nextcloud-talk",
  },
  zalo: { console: "https://bot.zapps.me/", guide: "docs/operations/chat-apps#zalo" },
  feishu: { console: "https://open.feishu.cn/app", guide: "docs/operations/chat-apps#feishu-lark" },
  wecom: {
    console: "https://work.weixin.qq.com/wework_admin/frame",
    guide: "docs/operations/chat-apps#wecom",
  },
  dingtalk: { console: "https://open-dev.dingtalk.com/", guide: "docs/operations/chat-apps#dingtalk" },
  ntfy: { guide: "docs/operations/chat-apps#ntfy" },
  gotify: { guide: "docs/operations/chat-apps#gotify" },
  pushover: { console: "https://pushover.net/apps/build", guide: "docs/operations/chat-apps#pushover" },
  webhooks: { guide: "docs/operations/chat-apps#signed-webhooks" },
  mobile_push: { guide: "docs/operations/mobile#notifications-on-phones" },
  web_search: { guide: "docs/operations/web-search" },
  papers: { guide: "docs/operations/web-search#scientific-papers" },
  places: { guide: "docs/operations/web-search#places" },
  together: {
    console: "https://api.together.ai/settings/api-keys",
    guide: "docs/operations/training#together-ai",
  },
  tuning_localai: { guide: "docs/operations/training#a-localai-of-yours" },
  traces: { guide: "docs/operations/traces" },
};

/** A service is set up or not; anything else has a value. */
export const isService = (setting: InstanceSetting) => setting.id in SERVICES;

/**
 * Set up, and not only there to say that it is off. A service with a "service" field says it,
 * even unsaved: scientific papers are searched from the start.
 */
export function isOn(setting: InstanceSetting): boolean {
  const service = setting.fields.find((f) => f.name === "service");
  if (service) return (service.value ?? service.default ?? "off") !== "off";
  // A service turned on by a switch (signed webhooks) is off while it is off, saved or not.
  const enabled = setting.fields.find((f) => f.name === "enabled");
  if (enabled) return (enabled.value ?? enabled.default ?? "false") === "true";
  return setting.source !== "default";
}

/**
 * The field saying whom the secrets were given for: they are asked again when it changes, as the
 * server does, so that a saved secret never goes to somebody else.
 */
export function anchorOf(setting: InstanceSetting): InstanceSettingField | undefined {
  return setting.fields.find((f) => (f.kind === "text" || f.kind === "choice") && f.required);
}

/** The entries of a list, as they are typed: one per line. */
export const asLines = (value: string | null | undefined) =>
  (value ?? "")
    .split(",")
    .map((v) => v.trim())
    .filter(Boolean)
    .join("\n");

/** Lines as the server takes a list. */
export const fromLines = (text: string) =>
  text
    .split(/[\n,]/)
    .map((v) => v.trim())
    .filter(Boolean)
    .join(",");

export type Draft = Record<string, string>;

/** What a form starts with; a secret is never sent back, so it starts empty. */
export function draftOf(setting: InstanceSetting, proposed: Record<string, string> = {}): Draft {
  return Object.fromEntries(
    setting.fields.map((f) => {
      const value = proposed[f.name] ?? f.value;
      return [f.name, f.kind === "secret" ? "" : f.kind === "list" ? asLines(value) : (value ?? "")];
    }),
  );
}

/** Whether a saved secret stays as it is when nothing is typed. */
export function keepsSecret(setting: InstanceSetting, field: InstanceSettingField, draft: Draft): boolean {
  if (field.kind !== "secret" || !field.set) return false;
  const anchor = anchorOf(setting);
  return !anchor || (draft[anchor.name] ?? "").trim() === (anchor.value ?? "");
}

/** Whether a field is about what is chosen in the form: a key only for a service that has one. */
export function isAbout(field: InstanceSettingField, draft: Draft): boolean {
  return !field.when || field.when.is.includes(draft[field.when.field] ?? "");
}

/** The first required field left empty keeps the form from being sent. */
export function isMissing(setting: InstanceSetting, draft: Draft): boolean {
  return setting.fields.some(
    (f) => f.required && isAbout(f, draft) && !draft[f.name]?.trim() && !keepsSecret(setting, f, draft),
  );
}

/** What is sent: a secret left empty is not (it is kept), unless it was taken away on purpose. */
export function valuesOf(setting: InstanceSetting, draft: Draft, removed: ReadonlySet<string>) {
  return Object.fromEntries(
    setting.fields.flatMap((f): [string, string][] => {
      if (!isAbout(f, draft)) return [];
      const value = draft[f.name] ?? "";
      if (f.kind === "secret" && !value.trim()) return removed.has(f.name) ? [[f.name, ""]] : [];
      return [[f.name, f.kind === "list" ? fromLines(value) : value.trim()]];
    }),
  );
}
