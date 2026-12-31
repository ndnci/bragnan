"use client";

import { useTranslations } from "next-intl";
import { WISHES } from "@bragnan/client/pages";
import { AskToMake } from "../AskToMake";

/** A page asked of Bragnan in one's own words, beside those made by hand. */
export function AskForPage() {
  const t = useTranslations("pages.wish");
  return (
    <AskToMake
      label={t("ask")}
      about={t("about")}
      example={t("example")}
      ideas={WISHES.map((w) => t(`ideas.${w}`))}
      send={t("send")}
      request={(wish) => t("request", { wish })}
    />
  );
}
