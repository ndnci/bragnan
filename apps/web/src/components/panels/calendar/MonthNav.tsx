"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { IconChevronLeft, IconChevronRight } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { addMonths, utc } from "@bragnan/client/calendar";
import { DisabledReason } from "../../Explain";

/** From one month (`YYYY-MM`) to another: before, after, and back to this one. */
export function MonthNav({
  id,
  month,
  now,
  onMonth,
}: {
  /** The id of the heading, which names the calendar under it. */
  id: string;
  month: string;
  /** The month of today. */
  now: string;
  onMonth: (month: string) => void;
}) {
  const t = useTranslations("tasks.calendar");
  const format = useFormatter();
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Tooltip label={t("previous")}>
        <ActionIcon
          variant="default"
          aria-label={t("previous")}
          onClick={() => onMonth(addMonths(month, -1))}
        >
          <IconChevronLeft size={16} className="rtl:rotate-180" />
        </ActionIcon>
      </Tooltip>
      <h3 id={id} className="m-0 min-w-[10rem] text-center text-sm font-semibold first-letter:uppercase">
        {format.dateTime(utc(`${month}-01`), { month: "long", year: "numeric", timeZone: "UTC" })}
      </h3>
      <Tooltip label={t("next")}>
        <ActionIcon variant="default" aria-label={t("next")} onClick={() => onMonth(addMonths(month, 1))}>
          <IconChevronRight size={16} className="rtl:rotate-180" />
        </ActionIcon>
      </Tooltip>
      <DisabledReason reason={month === now ? t("todayShown") : null}>
        <Button size="compact-xs" variant="default" disabled={month === now} onClick={() => onMonth(now)}>
          {t("today")}
        </Button>
      </DisabledReason>
    </div>
  );
}
