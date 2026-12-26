"use client";

import { UnstyledButton } from "@mantine/core";
import { IconCheck } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { NextModel } from "@bragnan/client/modelChoice";
import { THINKING, thinkingOff, type Thinking, type ThinkingChoice } from "@bragnan/client/thinking";
import { FormModal } from "../FormModal";

/**
 * How much the next request thinks before it answers (ADR-0170): as the model usually does, less or more. What the
 * model that would answer does not allow stays in the list, with its reason.
 */
export function ThinkingPicker({
  opened,
  onClose,
  value,
  onChange,
  choice,
  next,
}: {
  opened: boolean;
  onClose: () => void;
  value: Thinking | null;
  onChange: (value: Thinking | null) => void;
  choice: ThinkingChoice | undefined;
  next: NextModel | null;
}) {
  const t = useTranslations("thinking");
  return (
    <FormModal opened={opened} onClose={onClose} title={t("title")} size="md">
      <div className="flex flex-col gap-3">
        <p className="m-0 text-sm text-muted">{t("intro")}</p>
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {[null, ...THINKING].map((how) => {
            const off = how && thinkingOff(choice, next, how);
            const chosen = value === how;
            return (
              <li key={how ?? "auto"}>
                <UnstyledButton
                  aria-pressed={chosen}
                  disabled={Boolean(off)}
                  data-reason-shown
                  onClick={() => {
                    onChange(how);
                    onClose();
                  }}
                  className={`flex w-full items-start gap-3 rounded-xl border px-3.5 py-2.5 ${
                    chosen ? "border-accent" : "border-line"
                  } ${off ? "cursor-not-allowed" : "hover:border-accent"}`}
                >
                  <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span className={`text-sm font-medium ${off ? "text-muted" : ""}`}>
                      {t(`${how ?? "auto"}.name`)}
                    </span>
                    <span className="text-[13px] text-muted">
                      {off ? t(`off.${off}`) : t(`${how ?? "auto"}.about`)}
                    </span>
                  </span>
                  {chosen && (
                    <IconCheck size={16} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
                  )}
                </UnstyledButton>
              </li>
            );
          })}
        </ul>
      </div>
    </FormModal>
  );
}
