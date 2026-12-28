import { capital } from "@bragnan/client/capital";
import type en from "@bragnan/i18n/messages/en.json";
import { useTranslations } from "next-intl";
import type { Skill } from "./api";

type Shipped = keyof (typeof en)["skills"]["shipped"];

/**
 * How a skill is called and described in the language being read. The ones that come with Bragnan
 * have their texts in the catalogs of every language; once the person changed one, it is theirs and
 * shows their own words.
 */
export function useSkillText(): (
  skill: Pick<Skill, "name" | "description"> & { shipped?: Skill["shipped"] },
) => { title: string; description: string } {
  const t = useTranslations("skills.shipped");
  return (skill) => {
    const name = skill.shipped?.name as Shipped | undefined;
    if (!name || skill.shipped?.edited || !t.has(`${name}.title`))
      return { title: skill.name, description: skill.description };
    return { title: t(`${name}.title`), description: t(`${name}.description`) };
  };
}

/** The category of a skill, as the catalog of its source names it. */
export function categoryOf(skill: Pick<Skill, "origin">): string | undefined {
  const c = (skill.origin as { category?: unknown }).category;
  return typeof c === "string" ? c : undefined;
}

/** "weekly-review" → "Weekly review": the title proposed when a skill is published. */
export function titleOf(name: string): string {
  const words = name.replace(/-+/g, " ").trim();
  return capital(words);
}

/** Whether a skill answers a search, by any of the words people see and by its technical name. */
export function matches(query: string, ...texts: (string | undefined)[]): boolean {
  const plain = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const all = plain(texts.filter(Boolean).join(" "));
  return plain(query)
    .split(/\s+/)
    .every((w) => all.includes(w));
}
