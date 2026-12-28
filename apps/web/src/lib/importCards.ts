import * as shared from "@bragnan/client/imports";
import type { ImportPlace } from "@bragnan/client/imports";
import type { AgentImport } from "./api";
import type { PanelRoute } from "./routes";

export {
  cardsOfPreview,
  costOf,
  importFolders,
  IMPORT_PARTS,
  isPart,
  priceOf,
  progressOf,
  type ImportPlace,
} from "@bragnan/client/imports";

export interface ImportCard extends shared.ImportCard {
  route?: PanelRoute;
}

const ROUTES: Record<ImportPlace, ((r: NonNullable<AgentImport["report"]>) => PanelRoute) | null> = {
  memory: () => ({ panel: "memory", tab: "documents" }),
  conversations: () => ({ panel: "account", section: "import", view: "conversations" }),
  people: () => ({ panel: "memory", tab: "people" }),
  automations: () => ({ panel: "automations" }),
  tasks: () => ({ panel: "tasks" }),
  vault: () => ({ panel: "vault" }),
  skills: () => ({ panel: "skills" }),
  files: (r) => ({ panel: "files", folder: r.folder_id ?? undefined }),
  behind: null,
};

/** What is in Bragnan once it is done, each card opening its place. */
export function cardsOfReport(item: AgentImport): ImportCard[] {
  const r = item.report;
  if (!r) return [];
  return shared.cardsOfReport(item).map((c) => ({ ...c, route: ROUTES[c.place]?.(r) }));
}
