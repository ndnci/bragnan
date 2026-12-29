/**
 * Where the texts of the features of an instance are in the catalog (`contracts/features.json`): most have a setting of the
 * instance, whose words they share.
 */

/** The switches of the code sandbox say what they do on its card: the same words here. */
const IN_SANDBOX = ["internet", "browser", "app_builds", "workshop"] as const;
export const isInSandbox = (id: string): id is (typeof IN_SANDBOX)[number] =>
  (IN_SANDBOX as readonly string[]).includes(id);

/** Those that another setting of the instance turns on, or sets up: its words are theirs. */
const UNITS = ["web_search", "wake_phrase", "thinking", "traces"] as const;
export const isUnit = (id: string): id is (typeof UNITS)[number] => (UNITS as readonly string[]).includes(id);

/** Where the name and the description of a feature are, from the root of the catalog. */
export function wordsOf(id: string): { name: string; about: string } {
  if (isInSandbox(id)) return { name: `settings.sandbox.${id}.label`, about: `settings.sandbox.${id}.hint` };
  if (id === "voice") return { name: "features.voice.name", about: "features.voice.about" };
  const unit = isUnit(id) ? id : `feature_${id}`;
  return { name: `options.units.${unit}.name`, about: `options.units.${unit}.about` };
}
