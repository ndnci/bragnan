"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { IconCoins, IconTelescope, IconX } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { formatMoney } from "@bragnan/client/money";
import { formatMinutes, type RequestOptions } from "@bragnan/client/requestLimits";
import { useCurrency } from "../run/RequestLimits";

/** A chip of the composer: what the next request is given, what it means, and × to take it away. */
function Chip({
  icon,
  label,
  about,
  remove,
  onOpen,
  onRemove,
  testId,
}: {
  icon: ReactNode;
  label: string;
  about: string;
  remove: string;
  onOpen?: () => void;
  onRemove: () => void;
  testId: string;
}) {
  return (
    <span
      data-testid={testId}
      className="inline-flex max-w-full items-center gap-1 rounded-full border border-accent py-0.5 ps-2.5 pe-1 text-xs text-accent"
    >
      <Tooltip label={about} multiline maw={260} events={{ hover: true, focus: true, touch: true }}>
        {onOpen ? (
          <button
            type="button"
            className="inline-flex min-w-0 cursor-pointer items-center gap-1 border-0 bg-transparent p-0 text-inherit"
            aria-label={`${label}: ${about}`}
            onClick={onOpen}
          >
            {icon}
            <span className="truncate">{label}</span>
          </button>
        ) : (
          // Nothing to open: it only says what it means.
          <span tabIndex={0} className="inline-flex min-w-0 items-center gap-1">
            {icon}
            <span className="truncate">{label}</span>
            <span className="sr-only">: {about}</span>
          </span>
        )}
      </Tooltip>
      <Tooltip label={remove}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={20}
          radius="xl"
          aria-label={remove}
          onClick={onRemove}
        >
          <IconX size={12} />
        </ActionIcon>
      </Tooltip>
    </span>
  );
}

/** Deep research and the budget the next request goes with, near the composer (ADR-0098). */
export function RequestChips({
  options,
  onChange,
  onEdit,
}: {
  options: RequestOptions;
  onChange: (options: RequestOptions) => void;
  /** Opens the form of the budget and the time. */
  onEdit: () => void;
}) {
  const t = useTranslations("requestLimits.chip");
  const format = useFormatter();
  const currency = useCurrency();
  const amount =
    options.budgetMicros !== null && currency ? formatMoney(format, options.budgetMicros, currency) : null;
  const time = options.minutes !== null ? formatMinutes(format, options.minutes) : null;
  const budget =
    amount && time
      ? t("both", { amount, time })
      : amount
        ? t("amount", { amount })
        : time
          ? t("time", { time })
          : null;
  return (
    <>
      {options.research && (
        <Chip
          testId="research-chip"
          icon={<IconTelescope size={14} aria-hidden="true" />}
          label={t("research")}
          about={t("researchAbout")}
          remove={t("researchRemove")}
          onRemove={() => onChange({ ...options, research: false })}
        />
      )}
      {budget && (
        <Chip
          testId="budget-chip"
          icon={<IconCoins size={14} aria-hidden="true" />}
          label={budget}
          about={t("budgetAbout")}
          remove={t("budgetRemove")}
          onOpen={onEdit}
          onRemove={() => onChange({ ...options, budgetMicros: null, minutes: null })}
        />
      )}
    </>
  );
}
