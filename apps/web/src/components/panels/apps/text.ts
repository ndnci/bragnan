import { apiPermission } from "@bragnan/client/answerApp";
import type { App } from "@/lib/api";

type Localized = Record<string, string>;

/** Text in the reader's language, else English (always present in a manifest). */
export function localized(text: Localized, locale: string): string {
  return text[locale] ?? text[locale.split("-")[0] ?? "en"] ?? text.en ?? Object.values(text)[0] ?? "";
}

type T = (key: string, values?: Record<string, string | number>) => string;

/** What names the tools of a permission list: a version of an app, or an app's page. */
export type ToolTitles = {
  tools: { name: string; title: Localized }[];
  /** The APIs its page needs, where they are known by more than their short name. */
  apis?: { name: string; title: Localized }[];
};

/** The tool titles of an app's page, keyed by tool name. */
export function toolsOf(titles: Record<string, Localized>): ToolTitles {
  return { tools: Object.entries(titles).map(([name, title]) => ({ name, title })) };
}

/**
 * One permission as people read it. `version` gives tool titles; `secretLabels` the labels of
 * secrets when known.
 */
export function describePermission(
  permission: string,
  t: T,
  locale: string,
  version?: ToolTitles,
  secretLabels?: Record<string, string>,
): string {
  const asked = apiPermission(permission);
  if (asked) {
    const api = version?.apis?.find((x) => x.name === asked.api);
    return t(asked.sends ? "permissions.apiSend" : "permissions.apiRead", {
      asks: asked.asks,
      api: api ? localized(api.title, locale) : asked.api,
    });
  }
  const [kind, a, b] = permission.split(":");
  const toolTitle = (name: string) => {
    const tool = version?.tools.find((x) => x.name === name);
    return tool ? localized(tool.title, locale) : name;
  };
  switch (kind) {
    case "network":
      return t("permissions.network", { host: a ?? "" });
    case "storage":
      return t("permissions.storage", { mb: Number(a ?? 0) });
    case "secret":
      return t("permissions.secret", { name: secretLabels?.[a ?? ""] ?? a ?? "" });
    case "notifications":
      return t("permissions.notifications");
    case "tool":
      return b === "external"
        ? t("permissions.toolExternal", { tool: toolTitle(a ?? "") })
        : t("permissions.toolWrite", { tool: toolTitle(a ?? "") });
    default:
      return permission;
  }
}

/** What an update goes through, newest first: the version it brings and those skipped since `from`. */
export function versionsBetween<V extends { version: string }>(
  versions: V[],
  from: string | null | undefined,
  to: string,
): V[] {
  const start = versions.findIndex((v) => v.version === to);
  if (start < 0) return [];
  const end = versions.findIndex((v) => v.version === from);
  return versions.slice(start, end > start ? end : start + 1);
}

export function appName(app: App, locale: string) {
  return localized(app.name, locale);
}
