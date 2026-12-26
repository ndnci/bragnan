"use client";

import { Anchor } from "@mantine/core";
import { IconCheck, IconChecklist, IconFile, IconTableShortcut, IconUser } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import type { Cell, Field, Labels } from "@/lib/tables";
import { useTimeZone } from "@/lib/zoned";
import { WordBadge } from "../../Explain";
import { mantineColor } from "../tasks/meta";

const NAMED = { person: IconUser, file: IconFile, row: IconTableShortcut, task: IconChecklist } as const;

/** A number, an amount or what a column computes, as this person's language writes it. */
export function useNumbers() {
  const format = useFormatter();
  return (field: Pick<Field, "kind" | "options">, value: number) => {
    const { currency, decimals, unit } = field.options;
    const digits =
      typeof decimals === "number"
        ? { minimumFractionDigits: decimals, maximumFractionDigits: decimals }
        : { maximumFractionDigits: field.kind === "money" ? 2 : 4 };
    if (field.kind === "money" && currency)
      return format.number(value, { style: "currency", currency, ...digits });
    const text = format.number(value, digits);
    return unit ? `${text} ${unit}` : text;
  };
}

/** Dates as the person reads them; a day has no zone, an instant has theirs. */
export function useDays() {
  const format = useFormatter();
  const tz = useTimeZone();
  return (kind: "date" | "date_time", value: string) => {
    const at = new Date(kind === "date" ? `${value}T00:00:00Z` : value);
    if (Number.isNaN(at.getTime())) return value;
    return kind === "date"
      ? format.dateTime(at, { dateStyle: "medium", timeZone: "UTC" })
      : format.dateTime(at, { dateStyle: "medium", timeStyle: "short", timeZone: tz });
  };
}

/** What a cell says, in words alone: for a title, a label read aloud, the history. */
export function useWords() {
  const t = useTranslations("tables");
  const number = useNumbers();
  const day = useDays();
  return (field: Pick<Field, "kind" | "options">, value: Cell, labels: Labels = {}): string => {
    if (value === null || value === undefined || value === "") return "";
    if (typeof value === "boolean") return t(value ? "yes" : "no");
    if (typeof value === "number") return number(field, value);
    const choice = (id: string) => field.options.choices?.find((c) => c.id === id)?.name ?? id;
    if (Array.isArray(value))
      return value.map((id) => (field.kind === "tags" ? choice(id) : (labels[id] ?? t("gone")))).join(", ");
    if (field.kind === "choice") return choice(value);
    if (field.kind === "date" || field.kind === "date_time") return day(field.kind, value);
    return value;
  };
}

/** A cell as it is shown: a badge for a choice, a link that opens, a name for what lives elsewhere. */
export function CellView({
  field,
  value,
  labels,
  links = true,
}: {
  field: Field;
  value: Cell;
  labels: Labels;
  /** An address can be opened from here; not inside a button. */
  links?: boolean;
}) {
  const t = useTranslations("tables");
  const words = useWords();
  if (field.kind === "checkbox")
    return value === true ? (
      <IconCheck size={16} className="text-accent" role="img" aria-label={t("yes")} />
    ) : (
      <span className="sr-only">{t("no")}</span>
    );
  if (value === null || value === undefined || value === "") return null;
  if (field.kind === "choice" || field.kind === "tags") {
    const ids = Array.isArray(value) ? value : [String(value)];
    return (
      <span className="inline-flex flex-wrap gap-1">
        {ids.map((id) => {
          const choice = field.options.choices?.find((c) => c.id === id);
          return choice ? (
            <WordBadge
              key={id}
              size="sm"
              variant="light"
              tt="none"
              color={mantineColor(choice.color ?? "grey")}
            >
              {choice.name}
            </WordBadge>
          ) : null;
        })}
      </span>
    );
  }
  if (Array.isArray(value)) {
    const Icon = NAMED[field.kind as keyof typeof NAMED] ?? IconFile;
    return (
      <span className="inline-flex flex-wrap items-center gap-x-2.5 gap-y-1">
        {value.map((id) => (
          <span key={id} className="inline-flex min-w-0 items-center gap-1">
            <Icon size={14} stroke={1.7} className="shrink-0 text-muted" aria-hidden="true" />
            <span className={labels[id] ? "truncate" : "truncate text-muted"} dir="auto">
              {labels[id] ?? t("gone")}
            </span>
          </span>
        ))}
      </span>
    );
  }
  const text = words(field, value, labels);
  const href =
    field.kind === "url" && typeof value === "string" && /^https?:\/\//i.test(value)
      ? value
      : field.kind === "email"
        ? `mailto:${value}`
        : field.kind === "phone"
          ? `tel:${String(value).replace(/[^\d+]/g, "")}`
          : null;
  if (href && links)
    return (
      <Anchor
        href={href}
        target={field.kind === "url" ? "_blank" : undefined}
        rel="noopener noreferrer"
        size="sm"
        dir="ltr"
        onClick={(e) => e.stopPropagation()}
      >
        {field.kind === "url" ? text.replace(/^https?:\/\/(www\.)?/i, "").replace(/\/$/, "") : text}
      </Anchor>
    );
  return (
    <span dir={typeof value === "number" ? undefined : "auto"} className="tabular-nums">
      {text}
    </span>
  );
}
