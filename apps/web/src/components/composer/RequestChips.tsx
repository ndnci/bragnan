"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import {
  IconBolt,
  IconBulb,
  IconChecks,
  IconCoins,
  IconRun,
  IconShieldCheck,
  IconTargetArrow,
  IconTelescope,
  IconX,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { formatMoney } from "@bragnan/client/money";
import { formatMinutes, type RequestOptions } from "@bragnan/client/requestLimits";
import type { ThinkingOff } from "@bragnan/client/thinking";
import { urgentRule } from "@bragnan/client/urgent";
import { useUrgentRule } from "@/lib/preferences";
import { useCurrency } from "../run/RequestLimits";

/** A chip of the composer: what the next request is given, what it means, and × to take it away. */
function Chip({
  icon,
  label,
  about,
  remove,
  onOpen,
  onRemove,
  crossed = false,
  testId,
}: {
  icon: ReactNode;
  label: string;
  about: string;
  remove: string;
  onOpen?: () => void;
  onRemove: () => void;
  /** It does not apply any more; `about` says why. */
  crossed?: boolean;
  testId: string;
}) {
  return (
    <span
      data-testid={testId}
      className={`inline-flex max-w-full items-center gap-1 rounded-full border py-0.5 ps-2.5 pe-1 text-xs ${
        crossed ? "border-line text-muted" : "border-accent text-accent"
      }`}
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
            <span className={`truncate ${crossed ? "line-through" : ""}`}>{label}</span>
          </button>
        ) : (
          // Nothing to open: it only says what it means.
          <span tabIndex={0} className="inline-flex min-w-0 items-center gap-1">
            {icon}
            <span className={`truncate ${crossed ? "line-through" : ""}`}>{label}</span>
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

/** What is done in this conversation is accepted beforehand (ADR-0283): said as long as it is on, whatever is on screen. */
export function AcceptChip({ onRemove }: { onRemove: () => void }) {
  const t = useTranslations("acceptAll");
  return (
    <Chip
      testId="accept-chip"
      icon={<IconChecks size={14} aria-hidden="true" />}
      label={t("chip")}
      about={t("about")}
      remove={t("remove")}
      onRemove={onRemove}
    />
  );
}

/** A quick answer (ADR-0286): of the next message, or of the request at work. */
export function FastChip({ onRemove }: { onRemove: () => void }) {
  const t = useTranslations("fast");
  return (
    <Chip
      testId="fast-chip"
      icon={<IconRun size={14} aria-hidden="true" />}
      label={t("title")}
      about={t("about")}
      remove={t("remove")}
      onRemove={onRemove}
    />
  );
}

/** Whether it is urgent, a goal, checked before it answers, deep research, how much it thinks and the budget the next request goes with, near the
 *  composer (ADR-0098). */
export function RequestChips({
  options,
  onChange,
  onEdit,
  thinkingLost,
  onThinking,
}: {
  options: RequestOptions;
  onChange: (options: RequestOptions) => void;
  /** Opens the form of the budget and the time. */
  onEdit: () => void;
  /** Why the model that would answer cannot think as chosen, when it cannot. */
  thinkingLost: ThinkingOff | null;
  /** Opens the choice of how much it thinks. */
  onThinking: () => void;
}) {
  const t = useTranslations("requestLimits.chip");
  const tk = useTranslations("thinking");
  const tu = useTranslations("urgent");
  const tv = useTranslations("selfCheck");
  const tg = useTranslations("asGoal");
  const [rule] = useUrgentRule();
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
      {options.urgent && (
        <Chip
          testId="urgent-chip"
          icon={<IconBolt size={14} aria-hidden="true" />}
          label={tu("title")}
          about={tu(`hint.${urgentRule(rule)}`)}
          remove={tu("remove")}
          onRemove={() => onChange({ ...options, urgent: false })}
        />
      )}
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
      {options.goal && (
        <Chip
          testId="goal-chip"
          icon={<IconTargetArrow size={14} aria-hidden="true" />}
          label={tg("title")}
          about={tg("hint")}
          remove={tg("remove")}
          onRemove={() => onChange({ ...options, goal: false })}
        />
      )}
      {options.check && (
        <Chip
          testId="check-chip"
          icon={<IconShieldCheck size={14} aria-hidden="true" />}
          label={tv("title")}
          about={tv("hint")}
          remove={tv("remove")}
          onRemove={() => onChange({ ...options, check: false })}
        />
      )}
      {options.thinking && (
        <Chip
          testId="thinking-chip"
          icon={<IconBulb size={14} aria-hidden="true" />}
          label={tk(`${options.thinking}.chip`)}
          about={tk(thinkingLost ? `off.${thinkingLost}` : `${options.thinking}.about`)}
          crossed={thinkingLost !== null}
          remove={tk("remove")}
          onOpen={onThinking}
          onRemove={() => onChange({ ...options, thinking: null })}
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
