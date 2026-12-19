"use client";

import { CloseButton } from "@mantine/core";
import { useTranslations } from "next-intl";

/** What the person replaces in a template. */
export const BLANK = "___";

export const TEMPLATES = ["stock", "price", "jobs", "email", "watch"] as const;

/**
 * "New automation" (ADR-0066): ideas to fill in, above the composer. Picking one puts its sentence
 * in the composer with the first blank selected; Bragnan then writes the automation from it.
 */
export function AutomationTemplates({
  onPick,
  onClose,
}: {
  onPick: (text: string) => void;
  onClose: () => void;
}) {
  const t = useTranslations("automations.templates");
  return (
    <section
      aria-labelledby="automation-templates"
      className="flex flex-col gap-2 px-1 pb-2"
      data-testid="automation-templates"
    >
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <h2 id="automation-templates" className="m-0 text-sm font-medium">
            {t("title")}
          </h2>
          <p className="m-0 text-xs text-muted">{t("hint", { blank: BLANK })}</p>
        </div>
        <CloseButton size="sm" aria-label={t("close")} onClick={onClose} />
      </div>
      <ul className="m-0 grid list-none grid-cols-1 gap-1.5 p-0 sm:grid-cols-2">
        {TEMPLATES.map((k) => (
          <li key={k}>
            <button
              type="button"
              className="flex w-full cursor-pointer flex-col gap-0.5 rounded-xl border border-line bg-bg px-3 py-2 text-start transition-colors hover:border-accent/60"
              onClick={() => onPick(t(`items.${k}.text`, { blank: BLANK }))}
            >
              <span className="text-xs font-medium">{t(`items.${k}.label`)}</span>
              <span className="text-xs text-muted">{t(`items.${k}.text`, { blank: BLANK })}</span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
