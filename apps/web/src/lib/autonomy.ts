import type { components } from "@bragnan/sdk";

export type Autonomy = components["schemas"]["InstanceAutonomy"];
export type AutonomySettings = components["schemas"]["AutonomySettings"];
export type AutonomyMode = components["schemas"]["AutonomyMode"];

/** From the most careful, as the installer offers them. */
export const MODES = ["careful", "free_for_admins", "free"] as const satisfies readonly AutonomyMode[];

/** What asks even where Bragnan is free, each with its own switch. */
export const ALWAYS_ASKS = ["pay", "reveal", "erase", "outside", "open"] as const;

export type AlwaysAsks = (typeof ALWAYS_ASKS)[number];

/** The features of the code sandbox a mode opens, in the order of their own screen. */
const OPENED = ["internet", "browser", "workshop"] as const;

/** One thing a mode would change, from what is set now. */
export type ModeChange =
  | { what: "admins" | "others"; from: AutonomySettings["admins"]; to: AutonomySettings["admins"] }
  /** It would ask again. */
  | { what: "ask"; id: AlwaysAsks }
  | { what: "learning"; from: string; to: string };

/** What applying `mode` would change; nothing when everything is already so. */
export function modeChanges(now: Autonomy, mode: AutonomyMode): ModeChange[] {
  const preset = now.modes.find((m) => m.mode === mode);
  if (!preset) return [];
  const out: ModeChange[] = [];
  for (const what of ["admins", "others"] as const) {
    const from = now.settings[what];
    const to = preset.settings[what];
    if (from !== to) out.push({ what, from, to });
  }
  for (const id of ALWAYS_ASKS) {
    if (!now.settings[`ask_${id}`] && preset.settings[`ask_${id}`]) out.push({ what: "ask", id });
  }
  if (now.learning_changeable && now.learning !== preset.learning) {
    out.push({ what: "learning", from: now.learning, to: preset.learning });
  }
  return out;
}

/** The features that `mode` opens and that are closed now; none without a code sandbox. */
export function modeOpens(now: Autonomy, mode: AutonomyMode): (typeof OPENED)[number][] {
  const preset = now.modes.find((m) => m.mode === mode);
  const features = now.features;
  return preset?.opens_features && features ? OPENED.filter((f) => !features[f]) : [];
}
