/** The message being written: its words, its files, and what its request is given. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { emptyDraft, uploadName, type Draft } from "@bragnan/client/draft";
import { activeChoice, type NextModel } from "@bragnan/client/modelChoice";
import { NO_OPTIONS, type RequestOptions } from "@bragnan/client/requestLimits";
import { urgentRule, type Urgent } from "@bragnan/client/urgent";
import type { Session } from "@bragnan/client";
import { unwrap } from "@bragnan/sdk";
import { uploadFile, type PhoneFile } from "@/attach";
import { useApi, useApp } from "@/state";

export interface Message {
  text: string;
  draft: Draft<PhoneFile>;
  options: RequestOptions;
  /** The model chosen for this message only (ADR-0076). */
  model: NextModel | null;
}

export const emptyMessage: Message = { text: "", draft: emptyDraft, options: NO_OPTIONS, model: null };

export type Change = (change: (m: Message) => Message) => void;

/** Uploads its files, and gives their ids in their order. */
export async function uploadAll(
  session: Session,
  { items }: Draft<PhoneFile>,
  onProgress: (share: number | null) => void,
): Promise<string[]> {
  if (items.length === 0) return [];
  const now = new Date();
  const ids: string[] = [];
  onProgress(0);
  try {
    for (const [i, item] of items.entries()) {
      const file = { uri: item.file.uri, name: uploadName(item, now) };
      const kept = await uploadFile(session, file, null, (p) => onProgress((i + p) / items.length));
      ids.push(kept.id);
    }
    return ids;
  } finally {
    onProgress(null);
  }
}

/** The models the person may choose, and the one kept for every message until they change it. */
export function useModels(chosen: NextModel | null) {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const key = ["models", "choice", instance?.id];
  const choice = useQuery({
    queryKey: key,
    queryFn: () => unwrap(api.GET("/api/v1/models/choice", { params: { query: {} } })),
  });
  const onSuccess = () => qc.invalidateQueries({ queryKey: key });
  const keep = useMutation({
    mutationFn: (body: { provider_id: string; model: string }) =>
      unwrap(api.PUT("/api/v1/models/choice", { body })),
    onSuccess,
  });
  const clear = useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/v1/models/choice")),
    onSuccess,
  });
  return { choice: choice.data, active: activeChoice(chosen, choice.data?.kept), keep, clear };
}

/** The currency budgets are counted in on this instance, once known. */
export function useCurrency(): string | null {
  const api = useApi();
  const { instance } = useApp();
  const budgets = useQuery({
    queryKey: ["budgets", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/budgets")),
  });
  return budgets.data?.currency ?? null;
}

/** Which of their requests let an urgent one go first (ADR-0172); null on an instance that does not know it. */
export function useUrgentRule(): Urgent | null {
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const said: string | undefined = me.data?.user.preferences?.urgent;
  return said === undefined ? null : urgentRule(said);
}

/** Whether the role of the person has deep research; the instance decides, this only shows it. */
export function useMayResearch(): boolean {
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  return me.data?.role?.capabilities.includes("deep_research") ?? false;
}
