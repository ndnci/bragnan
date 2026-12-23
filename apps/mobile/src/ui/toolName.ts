/** What a tool is called in the language being read. */
import { useTranslations } from "use-intl";

/** A tool that an app or an MCP server brings has its own title, and so does what is not a tool. */
export function useToolName(): (tool: string | null | undefined, title: string) => string {
  const t = useTranslations("shared.tools");
  return (tool, title) => (tool && t.has(tool) ? t(tool) : title);
}
