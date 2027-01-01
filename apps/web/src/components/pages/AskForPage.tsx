"use client";

import { useTranslations } from "next-intl";
import { CHANGES, WISHES } from "@bragnan/client/pages";
import type { Page } from "@/lib/pages";
import { AskToMake } from "../AskToMake";
import { FormModal } from "../FormModal";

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

/** A change to a page that is there, asked the same way. */
export function AskToChange({ page, onClose }: { page: Page; onClose: () => void }) {
  const t = useTranslations("pages.rework");
  const send = useTranslations("pages.wish")("send");
  return (
    <FormModal opened onClose={onClose} title={t("open")} size="lg">
      <AskToMake
        label={t("ask")}
        about={t("about")}
        example={t("example")}
        ideas={CHANGES.map((c) => t(`ideas.${c}`))}
        send={send}
        request={(wish) => t("request", { name: page.name, wish })}
      />
    </FormModal>
  );
}
