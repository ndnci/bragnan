/**
 * The built-in tools by subject, in the order they are listed: the same on the web and on the phone.
 * Their names are in the catalogs (`tools.names`), and so are those of the subjects (`tools.groups`).
 */
import type { Action } from "./stages";

export const TOOL_GROUPS = {
  general: [
    "get_current_time",
    "update_plan",
    "delegate",
    "other_requests",
    "tell_request",
    "wait_for_request",
    "hand_over",
    "research_mode",
    "share_progress",
    "find_tools",
    "about_bragnan",
    "find_settings",
    "change_setting",
    "change_instance_setting",
    "propose_setting",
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
    "delete_requests",
    "rename_topic",
  ],
  tasks: [
    "list_tasks",
    "create_task",
    "update_task",
    "delete_task",
    "take_task",
    "set_goal",
    "list_goals",
    "change_goal",
    "list_reminders",
    "create_reminder",
    "cancel_reminder",
  ],
  tables: ["list_tables", "find_rows", "save_rows", "delete_rows", "change_table"],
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
    "find_contact",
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
    "write_office_file",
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
  apis: [
    "api_list",
    "api_search",
    "api_read",
    "api_write",
    "api_connect",
    "api_update",
    "api_remove",
    "list_mcp_servers",
    "connect_mcp_server",
    "update_mcp_server",
    "check_mcp_server",
    "remove_mcp_server",
  ],
  creation: ["create_image", "create_video", "create_audio"],
  automations: [
    "list_automations",
    "list_service_events",
    "read_automation",
    "create_automation",
    "change_automation",
    "set_morning_brief",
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
  computers: [
    "computer_list",
    "computer_files",
    "computer_change",
    "computer_run",
    "computer_look",
    "computer_act",
    "my_browser_read",
    "my_browser_act",
    "my_phone",
    "old_server_look",
    "old_server_change",
    "old_server_fetch",
    "old_server_leave",
  ],
  apps: [
    "app_authoring_guide",
    "app_draft_write",
    "app_draft_read",
    "app_draft_build",
    "app_draft_install",
    "app_from_answer",
    "app_page_apis",
    "app_page_connect",
    "app_catalog_search",
    "app_catalog_install",
    "app_draft_publish",
  ],
} as const;

export type ToolGroup = keyof typeof TOOL_GROUPS;
/** What an action is about: `installed` for what an app or an MCP server brings, `helper` for what is
 *  not a tool, as the work of a colleague. */
export type Subject = ToolGroup | "installed" | "helper";

const groupOf = new Map<string, ToolGroup>(
  Object.entries<readonly string[]>(TOOL_GROUPS).flatMap(([group, names]) =>
    names.map((name) => [name, group as ToolGroup] as const),
  ),
);

/** The subject of a built-in tool; undefined for those of installed apps. */
export function subjectOfTool(tool: string | null | undefined): ToolGroup | undefined {
  return tool ? groupOf.get(tool) : undefined;
}

export function subjectOf(step: Pick<Action, "kind" | "tool">): Subject {
  return step.kind === "tool" ? (subjectOfTool(step.tool) ?? "installed") : "helper";
}
