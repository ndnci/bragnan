import type { Schemas } from "@bragnan/sdk";
import {
  IconCode,
  IconEye,
  IconFileSearch,
  IconMessage2,
  IconMicrophone,
  type TablerIcon,
} from "@tabler/icons-react";
import { USE_ICONS } from "./modelUses";

/** What the screen of the models of this server shows (ADR-0087), apart from how it looks. */
export type LocalModelUse = Schemas["LocalModelUse"];
export type Assessment = Schemas["LocalModelAssessment"];
export type Reason = Schemas["LocalModelReason"];
export type LocalInstall = Schemas["LocalModelInstall"];
type View = Schemas["LocalModelsView"];

export const LOCAL_USE_ICONS: Record<LocalModelUse, TablerIcon> = {
  chat: IconMessage2,
  code: IconCode,
  vision: IconEye,
  embedding: IconFileSearch,
  transcription: IconMicrophone,
  ...USE_ICONS,
};

export const LOCAL_USES = [
  "chat",
  "code",
  "vision",
  "image",
  "video",
  "music",
  "sound",
  "speech",
  "transcription",
  "embedding",
] as const satisfies readonly LocalModelUse[];

/** Reasons that keep a model from being downloaded. */
const BLOCKING = ["gpu_needed", "memory_low", "disk_low"];
const REASONS = [...BLOCKING, "gpu_fits", "memory_fits", "gpu_shared", "memory_tight", "cpu_slow", "cpu_few"];

/** The text of a reason; one graphics card that is too small is not the same as none. */
export function reasonKey(r: Reason): string | null {
  if (!REASONS.includes(r.code)) return null;
  return r.code === "gpu_needed" && r.available_mb == null ? "gpu_none" : r.code;
}

/** Why a model cannot be downloaded here; none when it can. */
export const blocking = (a: Assessment): Reason[] =>
  a.rating === "cannot_run" ? a.reasons.filter((r) => BLOCKING.includes(r.code)) : [];

/** Where a model of the catalog stands on this server. */
export function standing(
  status: NonNullable<View["status"]>,
  id: string,
): { state: "available" | "installed" } | { state: "installing"; install: LocalInstall } {
  if (status.installed.some((m) => m.name === id)) return { state: "installed" };
  const install = status.installing.find((i) => i.name === id);
  return install ? { state: "installing", install } : { state: "available" };
}

/**
 * How often the screen asks again: while something is downloaded, while the part that runs the
 * models starts, and, once in a while, when it is being installed from this screen or another.
 */
export function pollLocalModels(v: View | undefined): number | false {
  if (!v) return false;
  if (!v.installed) return 15_000;
  if (!v.status) return 5_000;
  return v.status.installing.some((i) => i.state !== "failed") ? 2_000 : false;
}

/** The view the screen opens on: what is here, or the catalog when nothing is yet. */
export const firstView = (s: NonNullable<View["status"]>): "installed" | "catalog" =>
  s.installed.length + s.installing.length > 0 ? "installed" : "catalog";

/** The places a model is used, for the window that removes it, without those that are empty. */
export function usedPlaces(p: Schemas["LocalModelPlaces"]) {
  return (["profiles", "creations", "voices", "choices"] as const)
    .filter((k) => p[k] > 0)
    .map((k) => ({ place: k, count: p[k] }));
}
