import type en from "@bragnan/i18n/messages/en.json";
import { useTranslations } from "next-intl";

type Name = keyof (typeof en)["tools"]["names"];
export type ToolGroup = Exclude<keyof (typeof en)["tools"]["groups"], "installed">;

/** The built-in tools by subject, in the order they are listed. Their names are in the catalogs. */
export const TOOL_GROUPS: Record<ToolGroup, readonly Name[]> = {
  general: [
    "get_current_time",
    "update_plan",
    "delegate",
    "research_mode",
    "share_progress",
    "find_tools",
    "about_bragnan",
    "find_settings",
    "change_setting",
    "change_instance_setting",
    "show_in_app",
    "view_help",
    "request_feature",
    "use_skill",
    "save_skill",
    "improve_skill",
    "skill_catalog_search",
    "skill_catalog_install",
    "skill_publish",
  ],
  memory: [
    "remember",
    "recall",
    "forget_memory",
    "save_person",
    "search_conversations",
    "find_requests",
    "rename_topic",
  ],
  tasks: [
    "list_tasks",
    "create_task",
    "update_task",
    "delete_task",
    "list_reminders",
    "create_reminder",
    "cancel_reminder",
  ],
  calendar: [
    "calendar_list_events",
    "calendar_find_free_time",
    "calendar_create_event",
    "calendar_move_event",
    "calendar_delete_event",
  ],
  mail: [
    "mail_search",
    "mail_read",
    "mail_draft",
    "mail_send",
    "addresses_list",
    "addresses_create",
    "addresses_inbox",
    "addresses_read",
    "addresses_send",
  ],
  files: [
    "find_files",
    "read_file",
    "write_file",
    "drive_list",
    "drive_search",
    "drive_read",
    "drive_write",
    "drive_delete",
  ],
  web: [
    "web_search",
    "paper_search",
    "web_read",
    "browser_open",
    "browser_read",
    "browser_act",
    "browser_tabs",
    "browser_screenshot",
    "browser_downloads",
    "browser_handover",
    "browser_close",
    "call_api",
  ],
  apis: ["api_list", "api_search", "api_read", "api_write", "api_connect", "api_update", "api_remove"],
  creation: ["create_image", "create_video", "create_audio"],
  automations: [
    "list_automations",
    "create_automation",
    "create_automation_script",
    "update_automation_script",
    "test_automation_script",
  ],
  vault: ["find_credentials", "create_credential", "confirm_credential", "card_issue"],
  code: ["run_code", "run_code_online", "run_skill_script"],
  workshop: [
    "workshop_run",
    "workshop_run_online",
    "workshop_batch",
    "workshop_install",
    "workshop_files",
    "workshop_manage",
    "train_model",
    "ask_trained_model",
    "trainings",
    "train_robot",
    "teach_model",
  ],
  github: [
    "github_repos",
    "github_read",
    "github_search",
    "github_commit",
    "github_pull_request",
    "github_comment",
  ],
  apps: [
    "app_authoring_guide",
    "app_draft_write",
    "app_draft_read",
    "app_draft_build",
    "app_draft_install",
    "app_catalog_search",
    "app_catalog_install",
    "app_draft_publish",
  ],
};

const groupOf = new Map<string, ToolGroup>(
  (Object.keys(TOOL_GROUPS) as ToolGroup[]).flatMap((g) => TOOL_GROUPS[g].map((n) => [n, g] as const)),
);

/** The subject of a built-in tool; undefined for those of installed apps. */
export function subjectOfTool(tool: string | null | undefined): ToolGroup | undefined {
  return tool ? groupOf.get(tool) : undefined;
}

/**
 * What a tool is called in the language being read. A tool that an app or an MCP server brings has
 * its own title, and so does a step that is not a tool.
 */
export function useToolTitle(): (tool: string | null | undefined, title: string) => string {
  const t = useTranslations("tools.names");
  return (tool, title) => (tool && groupOf.has(tool) ? t(tool as Name) : title);
}

/**
 * What a tool does, in the language being read: one sentence for a list (`about`), or everything a
 * person needs to decide what it may do (`details`). `description` is what the model reads, in
 * English: it is shown only for a tool that an app or an MCP server brings.
 */
export function useToolText(length: "about" | "details"): (tool: string, description: string) => string {
  const t = useTranslations(`tools.${length}`);
  return (tool, description) => (groupOf.has(tool) ? t(tool as Name) : description);
}

/** The subjects tools are listed by; `installed` holds what apps and MCP servers bring. */
export const TOOL_SUBJECTS = [...(Object.keys(TOOL_GROUPS) as ToolGroup[]), "installed"] as const;
export type ToolSubject = (typeof TOOL_SUBJECTS)[number];

/** `tools` by subject, in the order of the lists; a subject without any is left out. */
export function bySubject<T extends { name: string }>(tools: readonly T[]) {
  return TOOL_SUBJECTS.map((subject) => ({
    subject,
    tools:
      subject === "installed"
        ? tools.filter((x) => !groupOf.has(x.name))
        : TOOL_GROUPS[subject].flatMap((n) => tools.filter((x) => x.name === n)),
  })).filter((g) => g.tools.length > 0);
}

type Listed = { name: string; title: string; description: string };

/**
 * `tools` by subject, as the options of a list: the built-in ones first, then those of installed
 * apps. `chosen` ones that are not there (a skill written on another instance) stay, last.
 */
export function useToolOptions(tools: readonly Listed[], chosen: readonly string[]) {
  const t = useTranslations();
  const title = useToolTitle();
  const about = useToolText("about");
  const option = (x: Listed) => ({
    value: x.name,
    label: title(x.name, x.title),
    hint: about(x.name, x.description),
    keywords: x.name,
  });
  const groups = (Object.keys(TOOL_GROUPS) as ToolGroup[]).map((g) => ({
    group: t(`tools.groups.${g}`),
    items: TOOL_GROUPS[g].flatMap((n) => tools.filter((x) => x.name === n)).map(option),
  }));
  const missing = chosen.filter((n) => !tools.some((x) => x.name === n));
  return [
    ...groups,
    { group: t("tools.groups.installed"), items: tools.filter((x) => !groupOf.has(x.name)).map(option) },
    {
      group: t("skills.fields.toolMissing"),
      items: missing.map((n) => option({ name: n, title: n, description: "" })),
    },
  ].filter((g) => g.items.length > 0);
}
