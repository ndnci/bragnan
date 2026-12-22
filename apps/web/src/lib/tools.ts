import type en from "@bragnan/i18n/messages/en.json";
import { subjectOfTool, TOOL_GROUPS as GROUPS, type ToolGroup } from "@bragnan/client/tools";
import { useTranslations } from "next-intl";

type Name = keyof (typeof en)["tools"]["names"];
export { subjectOfTool, type ToolGroup };

/** The built-in tools by subject (packages/client/src/tools.ts): each has its name in the catalogs. */
export const TOOL_GROUPS: Record<ToolGroup, readonly Name[]> = GROUPS;

/**
 * What a tool is called in the language being read. A tool that an app or an MCP server brings has
 * its own title, and so does a step that is not a tool.
 */
export function useToolTitle(): (tool: string | null | undefined, title: string) => string {
  const t = useTranslations("tools.names");
  return (tool, title) => (tool && subjectOfTool(tool) ? t(tool as Name) : title);
}

/**
 * What a tool does, in the language being read: one sentence for a list (`about`), or everything a
 * person needs to decide what it may do (`details`). `description` is what the model reads, in
 * English: it is shown only for a tool that an app or an MCP server brings.
 */
export function useToolText(length: "about" | "details"): (tool: string, description: string) => string {
  const t = useTranslations(`tools.${length}`);
  return (tool, description) => (subjectOfTool(tool) ? t(tool as Name) : description);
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
        ? tools.filter((x) => !subjectOfTool(x.name))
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
    { group: t("tools.groups.installed"), items: tools.filter((x) => !subjectOfTool(x.name)).map(option) },
    {
      group: t("skills.fields.toolMissing"),
      items: missing.map((n) => option({ name: n, title: n, description: "" })),
    },
  ].filter((g) => g.items.length > 0);
}
