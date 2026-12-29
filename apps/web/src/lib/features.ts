import { fold } from "@bragnan/client/table";
import { isInSandbox, isUnit, wordsOf } from "@bragnan/i18n/features";
import { useTranslations } from "next-intl";
import type { InstanceFeature } from "./api";

export { wordsOf };

/** The parts of the list, in the order they are read. */
export const FEATURE_GROUPS = ["web", "work", "voice", "share", "access", "guard"] as const;

export type FeatureFilter = "all" | "on" | "off";
export type FeatureWords = (id: string) => { name: string; about: string };

export function useFeatureWords(): FeatureWords {
  const t = useTranslations();
  return (id) => {
    const { name, about } = wordsOf(id);
    return { name: t(name), about: t(about) };
  };
}

/** The feature that a request to the administrators is about: a switch, or a part of the code sandbox. */
export function featureOf(proposal: { kind: string; target: string }): string | null {
  if (proposal.kind === "feature")
    return proposal.target === "search"
      ? "web_search"
      : isInSandbox(proposal.target) || proposal.target === "voice"
        ? proposal.target
        : null;
  if (proposal.kind !== "instance") return null;
  const { target } = proposal;
  return target.startsWith("feature_") ? target.slice("feature_".length) : isUnit(target) ? target : null;
}

/** Those with every word looked for in their name or their description, that are on or off as asked. */
export function shownFeatures<F extends Pick<InstanceFeature, "id" | "on">>(
  all: readonly F[],
  words: FeatureWords,
  typed: string,
  filter: FeatureFilter,
): F[] {
  const looked = fold(typed).split(/\s+/).filter(Boolean);
  return all.filter((f) => {
    const { name, about } = words(f.id);
    const text = fold(`${name} ${about}`);
    return (filter === "all" || f.on === (filter === "on")) && looked.every((word) => text.includes(word));
  });
}
