"use client";

import { Button } from "@mantine/core";
import { useTranslations } from "next-intl";
import { lacks, LOOKS } from "@/lib/tableLooks";
import type { Field } from "@/lib/tables";
import { DisabledReason } from "../../Explain";
import { LOOK_ICONS } from "./kinds";
import type { Viewing } from "./useView";

/** The same rows, looked at in another way. */
export function LookPicker({ fields, viewing }: { fields: readonly Field[]; viewing: Viewing }) {
  const t = useTranslations("tables.looks");
  return (
    <div data-views role="group" aria-label={t("title")} className="flex flex-wrap items-center gap-1">
      {LOOKS.map((look) => {
        const Icon = LOOK_ICONS[look];
        const lacking = lacks(look, fields);
        const on = viewing.kind === look;
        return (
          <DisabledReason key={look} reason={lacking && !on ? t(`lacks.${lacking}`) : null}>
            <Button
              size="compact-sm"
              variant={on ? "light" : "subtle"}
              color={on ? "accent" : "gray"}
              aria-pressed={on}
              disabled={!!lacking && !on}
              leftSection={<Icon size={14} aria-hidden="true" />}
              onClick={() => viewing.changeKind(look)}
            >
              {t(look)}
            </Button>
          </DisabledReason>
        );
      })}
    </div>
  );
}
