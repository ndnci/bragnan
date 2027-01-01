/** The message being written: its words, its files, and what its request is given. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  emptyDraft,
  sameFiles,
  sentDraft,
  stillThere,
  uploadName,
  withReferences,
  type Draft,
  type SentFile,
} from "@bragnan/client/draft";
import { activeChoice, type NextModel } from "@bragnan/client/modelChoice";
import {
  NO_OPTIONS,
  optionsOf,
  sameOptions,
  usualOptions,
  withOption,
  type RequestOptions,
} from "@bragnan/client/requestLimits";
import { urgentRule, type Urgent } from "@bragnan/client/urgent";
import type { Session } from "@bragnan/client";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useCallback, useMemo, useState } from "react";
import type { Accepting } from "@/accepting";
import type { Hurrying } from "@/hurrying";
import { uploadFile, type PhoneFile } from "@/attach";
import { usePreferences } from "@/layout";
import { useApi, useApp } from "@/state";

export interface Message {
  text: string;
  draft: Draft<PhoneFile>;
  options: RequestOptions;
  /** The model chosen for this message only (ADR-0076). */
  model: NextModel | null;
  /** It was sent before, and is being changed (ADR-0199). */
  edits?: Edited;
}

/** A message being changed, as it was sent, and what was being written, which comes back after it. */
export interface Edited {
  id: string;
  text: string;
  files: SentFile[];
  options: RequestOptions;
  before: Message;
}

export const emptyMessage: Message = { text: "", draft: emptyDraft, options: NO_OPTIONS, model: null };

/** The message of a request, back where it is written. */
export function edited(run: Schemas["RunDto"], now: Message): Message {
  const [text, files, options] = [run.question ?? "", stillThere(run.files), optionsOf(run)];
  return {
    text,
    draft: sentDraft(files, (f) => ({ uri: "", name: f.name, type: f.mime, size: f.size, lastModified: 0 })),
    options,
    model: null,
    edits: { id: run.id, text, files, options, before: now.edits?.before ?? now },
  };
}

/** What was being written before a message was changed; the same message when none is. */
export const asBefore = (m: Message): Message => m.edits?.before ?? m;

/** Nothing was changed in it: the same request would be asked twice. */
export const unchanged = ({ text, draft, options, model, edits }: Message): boolean =>
  !!edits &&
  !model &&
  text.trim() === edits.text.trim() &&
  sameFiles(draft.items, edits.files) &&
  sameOptions(options, edits.options);

export type Change = (change: (m: Message) => Message) => void;

/** What the person gives every new request unless they choose otherwise for it (ADR-0269). */
export function useUsual(): RequestOptions {
  const { said } = usePreferences();
  const { choice } = useModels(null);
  const research = useMay("deep_research");
  const check = useFeature("self_check");
  const acceptAll = useFeature("accept_all");
  const fast = useFeature("fast");
  const thinking = choice?.thinking?.allowed !== false;
  return useMemo(
    () => usualOptions(said, { thinking, research, check, acceptAll, fast }),
    [said, thinking, research, check, acceptAll, fast],
  );
}

/** Whether everything is accepted where the message goes (ADR-0283), and what changes it. */
export interface Accepts {
  /** An administrator left it on. */
  offered: boolean;
  on: boolean;
  /** Others write in this conversation: it cannot be. */
  shared: boolean;
  set: (on: boolean) => void;
}

/**
 * The conversation on screen, at once; or, while a message is changed or nothing is on screen, the one it starts.
 * `together`: others write there, in a shared space, and what is done is accepted one by one.
 */
export function useAccepts(
  message: Message,
  onChange: Change,
  accepting: Accepting | null,
  together = false,
): Accepts {
  const offered = useFeature("accept_all");
  if (accepting && !message.edits) return { offered, ...accepting };
  return {
    offered,
    on: offered && !together && message.options.acceptAll,
    shared: together,
    set: (on) => onChange((m) => ({ ...m, options: { ...m.options, acceptAll: on } })),
  };
}

/** Whether a quick answer is given (ADR-0286), and what changes it. */
export interface Hurries {
  /** An administrator left it on. */
  offered: boolean;
  on: boolean;
  /** It is for the request at work, which answers with what it has. */
  now: boolean;
  set: (on: boolean) => void;
}

/** The request at work, at once; or the message being written. */
export function useHurries(message: Message, onChange: Change, hurrying: Hurrying | null): Hurries {
  const offered = useFeature("fast");
  if (hurrying && !message.edits) return { offered, on: hurrying.on, now: true, set: hurrying.set };
  return {
    offered,
    on: offered && message.options.fast,
    now: false,
    set: (fast) => onChange((m) => ({ ...m, options: withOption(m.options, { fast }) })),
  };
}

/** The message being written. Until its options are changed for it, it has those the person usually gives. */
export function useWritten(usual: RequestOptions) {
  // `NO_OPTIONS` itself, and not a copy of it, says that nothing was changed.
  const [kept, setKept] = useState<Message>(emptyMessage);
  const message = useMemo(
    () => (kept.options === NO_OPTIONS ? { ...kept, options: usual } : kept),
    [kept, usual],
  );
  const setMessage = useCallback(
    (to: Message | ((m: Message) => Message)) =>
      setKept((m) => {
        const next =
          typeof to === "function" ? to(m.options === NO_OPTIONS ? { ...m, options: usual } : m) : to;
        return next.options === usual ? { ...next, options: NO_OPTIONS } : next;
      }),
    [usual],
  );
  return [message, setMessage] as const;
}

/** A message as the instance gets it, wherever it goes. `see`: the words that name a file in it. */
export const bodyOf = (
  { text, draft, model, options }: Message,
  attachments: string[],
  see: (name: string) => string,
) => ({
  text: withReferences(text.trim(), draft.items, see),
  attachments,
  model: model ? { provider_id: model.provider_id, model: model.model } : undefined,
  research: options.research || undefined,
  thinking: options.thinking ?? undefined,
  urgent: options.urgent || undefined,
  check: options.check || undefined,
  fast: options.fast || undefined,
  goal: options.goal || undefined,
  budget_micros: options.budgetMicros ?? undefined,
  time_limit_min: options.minutes ?? undefined,
});

/** Uploads its files, and gives their ids in their order. `space`: the shared space they are kept in. */
export async function uploadAll(
  session: Session,
  { items }: Draft<PhoneFile>,
  onProgress: (share: number | null) => void,
  space?: string,
): Promise<string[]> {
  // Those of a message that is changed are there already.
  if (items.every((i) => i.sent)) return items.flatMap((i) => i.sent ?? []);
  const now = new Date();
  const ids: string[] = [];
  onProgress(0);
  try {
    for (const [i, item] of items.entries()) {
      if (item.sent) {
        ids.push(item.sent);
        continue;
      }
      const file = { uri: item.file.uri, name: uploadName(item, now) };
      const kept = await uploadFile(session, file, { forMessage: true, space }, (p) =>
        onProgress((i + p) / items.length),
      );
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

/** Whether an administrator left this feature on for them (ADR-0157). */
export function useFeature(id: string): boolean {
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  return me.data?.features?.includes(id) ?? false;
}

/** Whether the screens of a feature are in this person's menus: it is on, and they did not hide it (ADR-0238). An
 *  instance from before says nothing of it, and has what is asked here. */
export function useInMenus(id: string): boolean {
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  if (!me.data) return false;
  const hidden: string[] | undefined = me.data.user.preferences.hidden_features;
  return hidden === undefined || (me.data.features.includes(id) && !hidden.includes(id));
}

/** Whether the role of the person has this; the instance decides, this only shows it. */
export function useMay(capability: "deep_research" | "automations" | "features"): boolean {
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  return me.data?.role?.capabilities.includes(capability) ?? false;
}
