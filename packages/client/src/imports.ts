/** What an import of another assistant holds and brings, card by card, for the web and the phone (ADR-0135). */
import type { Schemas } from "@bragnan/sdk";
import { folderPaths } from "./folders";

type AgentImport = Schemas["AgentImport"];
type AgentImportPart = Schemas["AgentImportPart"];
type AgentImportPreview = Schemas["AgentImportPreview"];
type AgentImportCost = Schemas["AgentImportCost"];

/** Where the things of an import go: one card each. */
export const IMPORT_PLACES = [
  "memory",
  "conversations",
  "people",
  "automations",
  "tasks",
  "vault",
  "skills",
  "files",
  "behind",
] as const;
export type ImportPlace = (typeof IMPORT_PLACES)[number];

/** The cards that can be left aside: what they hold stays in the archive. */
export const IMPORT_PARTS = [
  "memory",
  "conversations",
  "automations",
  "tasks",
  "skills",
  "files",
] as const satisfies readonly (ImportPlace & AgentImportPart)[];

export const isPart = (place: ImportPlace): place is AgentImportPart =>
  (IMPORT_PARTS as readonly string[]).includes(place);

export interface ImportCard {
  place: ImportPlace;
  /** Null while nobody can know: people are found by reading. */
  count: number | null;
  /** The rest of what the card says, for its second line. */
  more: { bytes?: number; messages?: number; projects?: number; background?: number };
  /** Something expected is not there. */
  short?: boolean;
}

/** What it ran without a model. An instance older than the phone app says nothing of it. */
export const programsOf = (x: { programs?: Schemas["AgentImportProgram"][] }) => x.programs ?? [];

/** What Bragnan would do itself instead of what the other assistant used (ADR-0239). */
export type Better = Schemas["AgentImportBetter"];
/** An instance older than the phone app proposes nothing. */
export const betterOf = (x: { proposals?: Better[] }) => x.proposals ?? [];
/** Those that wait for a yes. */
export const waitingOf = (x: { proposals?: Better[] }) =>
  betterOf(x).filter((p) => p.state === "proposed" || p.state === "not_done");

/** What the person said of each: the others are ticked when Bragnan advises them. */
export type Picks = Readonly<Record<string, boolean>>;
/** Another one that takes the same name is not the one they answered. */
const nameOf = (p: Better) => `${p.id} ${p.title}`;
export const isPicked = (picks: Picks, p: Better) =>
  picks[nameOf(p)] ?? (p.advised && p.state !== "not_done");
export const pick = (picks: Picks, p: Better, on: boolean): Picks => ({ ...picks, [nameOf(p)]: on });
/** Only this one, when nothing was going to be done. */
export const pickOnly = (all: Better[], one: Better): Picks =>
  all.reduce<Picks>((picks, p) => pick(picks, p, p.id === one.id), {});
export const pickedIds = (all: Better[], picks: Picks) =>
  all.filter((p) => isPicked(picks, p)).map((p) => p.id);

/** They give their data as a file, or keep it on a computer without SSH: there is no server to look at. */
const FILE_ONLY = new Set([
  "chatgpt",
  "claude",
  "gemini",
  "grok",
  "deepseek",
  "mistral",
  "perplexity",
  "jan",
  "chatbox",
]);
/** The way to import that is advised for who comes from there, or from who knows where. */
export const advisedWay = (from: string | null): "archive" | "ssh" =>
  from !== null && FILE_ONLY.has(from) ? "archive" : "ssh";

const sum = (values: number[]) => values.reduce((a, b) => a + b, 0);

/** Whether Bragnan can meet people in it: only what is read tells it who they are. */
const readable = (p: AgentImportPreview) => p.digest.conversations.length + p.digest.documents.pieces > 0;

/** What an archive holds and where each kind goes, before anything is imported. Nothing is left without a card. */
export function cardsOfPreview(p: AgentImportPreview): ImportCard[] {
  const cards: ImportCard[] = [
    { place: "memory", count: p.instructions.length + p.memory.length, more: {} },
    {
      place: "conversations",
      count: sum(p.conversations.map((c) => c.conversations + c.branches)),
      more: {
        messages: sum(p.conversations.map((c) => c.messages)),
        background: sum(p.conversations.map((c) => c.helpers + c.automations)),
      },
    },
    { place: "people", count: null, more: {} },
    { place: "automations", count: p.automations.length + programsOf(p).length, more: {} },
    {
      place: "tasks",
      count: sum(p.projects.map((x) => x.tasks)),
      more: { projects: p.projects.length },
    },
    { place: "vault", count: p.secrets.length, more: {} },
    { place: "skills", count: p.skills.filter((s) => !s.error).length, more: {} },
    { place: "files", count: p.files_total, more: { bytes: p.files_bytes } },
    { place: "behind", count: p.logins.length + p.not_imported.length, more: {} },
  ];
  return cards.filter((c) => (c.place === "people" ? readable(p) : (c.count ?? 0) > 0 || hasMore(c)));
}

const hasMore = (c: ImportCard) => sum([c.more.background ?? 0, c.more.projects ?? 0]) > 0;

/** What is in Bragnan once it is done. */
export function cardsOfReport(item: AgentImport): ImportCard[] {
  const r = item.report;
  if (!r) return [];
  const missing = (what: string) =>
    r.check?.lines.some((l) => l.what === what && l.there < l.expected) ?? false;
  const people = item.digest.report?.people ?? 0;
  const cards: ImportCard[] = [
    {
      place: "memory",
      count: r.instructions + r.memory_documents + r.documents + r.documents_known,
      more: {},
    },
    {
      place: "conversations",
      count: r.conversations + r.conversation_duplicates,
      more: { messages: r.messages, background: r.background },
      short: missing("conversations") || missing("messages"),
    },
    {
      place: "people",
      count: item.digest.status === "none" ? 0 : people,
      more: {},
    },
    {
      place: "automations",
      count: r.automations + r.automations_known + programsOf(r).length,
      more: {},
      short: missing("automations"),
    },
    {
      place: "tasks",
      count: r.tasks + r.tasks_known,
      more: { projects: r.projects },
      short: missing("tasks"),
    },
    {
      place: "vault",
      count: r.secrets.filter((s) => s.outcome === "vault" || s.outcome === "provider").length,
      more: {},
      short: r.secrets.some((s) => s.outcome === "failed"),
    },
    {
      place: "skills",
      count: r.skills.filter((s) => s.skill_id).length,
      more: {},
    },
    {
      place: "files",
      count: r.files_copied,
      more: { bytes: r.files_bytes },
      short: missing("files"),
    },
    { place: "behind", count: r.logins.length + r.not_imported.length, more: {} },
  ];
  return cards.filter((c) => (c.count ?? 0) > 0 || c.short || hasMore(c));
}

/** The folders an import can go in. `Imports` itself is offered apart, made already or not. */
export const importFolders = (folders: Parameters<typeof folderPaths>[0]) =>
  folderPaths(folders).filter((f) => f.label !== "Imports");

/** How far an import is, between 0 and 1: every step weighs what it has to do. */
export function progressOf(steps: AgentImport["steps"]): number {
  const weight = (s: AgentImport["steps"][number]) => Math.max(1, s.total);
  const all = sum(steps.map(weight));
  if (all === 0) return 0;
  const done = steps.map((s) =>
    s.state === "done" ? weight(s) : s.total > 0 ? Math.min(s.done, s.total) : 0,
  );
  return sum(done) / all;
}

/** What reading all of this would take (ADR-0056). */
export function costOf(costs: (AgentImportCost | null | undefined)[]): AgentImportCost {
  return costs.reduce<AgentImportCost>(
    (all, c) => ({
      pieces: all.pieces + (c?.pieces ?? 0),
      tokens_in: all.tokens_in + (c?.tokens_in ?? 0),
      tokens_out: all.tokens_out + (c?.tokens_out ?? 0),
    }),
    { pieces: 0, tokens_in: 0, tokens_out: 0 },
  );
}

/** Its price in the currency of the model, or null when nobody entered it. */
export const priceOf = (cost: AgentImportCost, price: AgentImport["price"]): number | null =>
  price ? (cost.tokens_in * price.input_per_mtok + cost.tokens_out * price.output_per_mtok) / 1e12 : null;
