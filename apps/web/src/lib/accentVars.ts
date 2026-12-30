import { accentOn, tintOf, type Accent } from "@bragnan/client/accents";
import { tintedHex } from "@bragnan/presence/tint";

/** The colour this browser had last: the server writes the page in it. */
export const ACCENT_COOKIE = "bragnan_accent";

/** What app/globals.css makes `--accent` and the light behind the sphere of, by day and by night. */
export function accentVars(accent: Accent): Record<`--${string}`, string> {
  const tint = tintOf(accent);
  return {
    "--accent-day": accentOn(accent, "light"),
    "--accent-night": accentOn(accent, "dark"),
    "--orb-glow-day": `${tintedHex("#a28bff", tint)}21`,
    "--orb-glow-night": `${tintedHex("#7560e0", tint)}20`,
  };
}
