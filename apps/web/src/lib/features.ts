import { fold } from "@bragnan/client/table";
import { useTranslations } from "next-intl";
import type { InstanceFeature } from "./api";

/** The parts of the list, in the order they are read. */
export const FEATURE_GROUPS = ["web", "work", "voice", "share", "access", "guard"] as const;

export type FeatureFilter = "all" | "on" | "off";
export type FeatureWords = (id: string) => { name: string; about: string };

/** The switches of the code sandbox say what they do on its card: the same words here. */
const IN_SANDBOX = ["internet", "browser", "app_builds", "workshop"] as const;
const isInSandbox = (id: string): id is (typeof IN_SANDBOX)[number] =>
  (IN_SANDBOX as readonly string[]).includes(id);

/** Those that another setting of the instance turns on, or sets up: its words are theirs. */
const UNITS = ["web_search", "wake_phrase", "thinking", "traces"] as const;
const isUnit = (id: string): id is (typeof UNITS)[number] => (UNITS as readonly string[]).includes(id);

/** Where the name and the description of a feature are, from the root of the catalog. */
export function wordsOf(id: string): { name: string; about: string } {
  if (isInSandbox(id)) return { name: `settings.sandbox.${id}.label`, about: `settings.sandbox.${id}.hint` };
  if (id === "voice") return { name: "features.voice.name", about: "features.voice.about" };
  const unit = isUnit(id) ? id : `feature_${id}`;
  return { name: `options.units.${unit}.name`, about: `options.units.${unit}.about` };
}

export function useFeatureWords(): FeatureWords {
  const t = useTranslations();
  return (id) => {
    const { name, about } = wordsOf(id);
    return { name: t(name), about: t(about) };
  };
}

/** Those with every word looked for in their name or their description, that are on or off as asked. */
export function shownFeatures(
  all: readonly InstanceFeature[],
  words: FeatureWords,
  typed: string,
  filter: FeatureFilter,
): InstanceFeature[] {
  const looked = fold(typed).split(/\s+/).filter(Boolean);
  return all.filter((f) => {
    const { name, about } = words(f.id);
    const text = fold(`${name} ${about}`);
    return (filter === "all" || f.on === (filter === "on")) && looked.every((word) => text.includes(word));
  });
}
