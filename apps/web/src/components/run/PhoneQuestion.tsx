"use client";

import { eventLines, wantOf, type PhoneAsks, type Written } from "@bragnan/client/phone";
import { Button } from "@mantine/core";
import { IconDeviceMobileQuestion } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useId, type ReactNode } from "react";
import { useDecideApproval } from "@/lib/api";
import { useNotify } from "../panels/ui";

/**
 * The assistant asks the person's phone (ADR-0171): what it wants and why. Only the phone can answer; from here, the
 * person can say that it will not.
 */
export function PhoneQuestion({ id, asks, children }: { id: string; asks: PhoneAsks; children?: ReactNode }) {
  const t = useTranslations("run.phone");
  const format = useFormatter();
  const notify = useNotify();
  const decide = useDecideApproval();
  const label = useId();
  const say = (d: Date, how: Written) => format.dateTime(d, how);
  const [want, names] = wantOf(asks.want, say);
  return (
    <div
      role="group"
      aria-labelledby={label}
      className="flex flex-col gap-2.5 text-start"
      data-testid="phone-question"
    >
      <div className="flex items-center gap-2">
        <IconDeviceMobileQuestion size={18} className="shrink-0 text-accent" aria-hidden="true" />
        <p id={label} className="m-0 flex-1 text-sm font-medium">
          {t("title")}
        </p>
      </div>
      <div className="flex flex-col gap-1 text-sm">
        <p className="m-0 font-medium [overflow-wrap:anywhere]">{t(`want.${want}`, names)}</p>
        {eventLines(asks.want, say).map((line) => (
          <p key={line} className="m-0 whitespace-pre-line [overflow-wrap:anywhere]">
            {line}
          </p>
        ))}
        <p className="m-0 text-muted [overflow-wrap:anywhere]">{asks.why}</p>
      </div>
      <p className="m-0 text-xs text-muted">{t("hint")}</p>
      <div className="flex flex-wrap items-center gap-2">
        {children}
        <span className="flex-1" />
        <Button
          size="compact-sm"
          radius="xl"
          variant="default"
          loading={decide.isPending}
          onClick={() => decide.mutate({ id, approve: false }, { onError: notify.error })}
        >
          {t("decline")}
        </Button>
      </div>
    </div>
  );
}
