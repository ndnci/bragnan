import {
  IconAtom,
  IconBrain,
  IconChartCandle,
  IconCube,
  IconDna,
  IconFileText,
  IconFlask,
  IconLetterR,
  IconMap,
  IconMathFunction,
  IconStethoscope,
  IconTable,
  IconTarget,
  IconTelescope,
  IconWaveSine,
  IconWind,
  type TablerIcon,
} from "@tabler/icons-react";
import type { ScienceKit, ScienceKits } from "./api";

/** The kits of `kits/kits.json` (ADR-0100), each with its icon; a test checks the list. */
export const KIT_ICONS: Record<string, TablerIcon> = {
  data: IconTable,
  maths: IconMathFunction,
  r: IconLetterR,
  ml: IconBrain,
  cad: IconCube,
  simulation: IconAtom,
  cfd: IconWind,
  chemistry: IconFlask,
  biology: IconDna,
  medicine: IconStethoscope,
  maps: IconMap,
  finance: IconChartCandle,
  optimisation: IconTarget,
  astronomy: IconTelescope,
  signal: IconWaveSine,
  writing: IconFileText,
};

/** What keeps the workshop from taking kits now, if anything: one key of `kits.workshop`. */
export function workshopBlock(v: ScienceKits): "unconfigured" | "off" | "image" | null {
  if (!v.workshop.configured) return "unconfigured";
  if (!v.workshop.on) return "off";
  if (!v.workshop.ready) return "image";
  return null;
}

/** The worker is on it: nothing else can be asked of this kit until it is done. */
export const busy = (k: ScienceKit) =>
  k.state === "waiting" || k.state === "installing" || k.state === "removing";

/**
 * Why a kit cannot be installed (or updated) here, as a key of `kits.why`; null when it can.
 * The server refuses the same, apart from the disk, which only the controller can tell for sure.
 */
export function cannotInstall(v: ScienceKits, k: ScienceKit): string | null {
  const block = workshopBlock(v);
  if (block) return `workshop.${block}`;
  if (busy(k)) return "busy";
  if (k.reasons.includes("processor")) return "reasons.processor";
  if (k.reasons.includes("disk")) return "reasons.disk";
  return null;
}

/** The kits the workshop has, then those being worked on, then the rest, each in catalog order. */
export function ordered(kits: readonly ScienceKit[]): ScienceKit[] {
  const rank = (k: ScienceKit) => (k.state === "ready" ? 0 : k.state ? 1 : 2);
  return [...kits].sort((a, b) => rank(a) - rank(b));
}
