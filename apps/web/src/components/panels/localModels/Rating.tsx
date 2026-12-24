"use client";

import { Tooltip } from "@mantine/core";
import { IconMoodEmpty, IconMoodSad, IconMoodSmile } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import {
  LOCAL_USE_ICONS,
  reasonKey,
  type Assessment,
  type LocalModelUse,
  type Reason,
} from "@/lib/localModels";

const FACES = {
  suited: { icon: IconMoodSmile, color: "text-ok" },
  limited: { icon: IconMoodEmpty, color: "text-warn" },
  cannot_run: { icon: IconMoodSad, color: "text-danger" },
} as const;

/** Amounts of memory and disk, as people read them. */
export function useSizes() {
  const format = useFormatter();
  const gb = (mb: number) =>
    format.number(mb / 1024, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 });
  const bytes = (n: number) =>
    n >= 2 ** 30
      ? gb(n / 2 ** 20)
      : format.number(n / 2 ** 20, { style: "unit", unit: "megabyte", maximumFractionDigits: 0 });
  /** What follows a number of megabytes someone types: " MB", " Mo"… */
  const mbSuffix = format
    .number(1, { style: "unit", unit: "megabyte", maximumFractionDigits: 0 })
    .replace(/^\p{N}+/u, "");
  return { gb, bytes, mbSuffix };
}

/** A reason in words, with its figures; one this version does not know is left out. */
export function useReason() {
  const t = useTranslations("settings.localModels.reasons");
  const { gb } = useSizes();
  return (r: Reason): string | null => {
    const key = reasonKey(r);
    if (!key) return null;
    // Processor cores are a number, everything else an amount of memory or disk.
    if (key === "cpu_few") return t(key, { cores: r.available_mb ?? 0 });
    return t(key, { needed: gb(r.needed_mb ?? 0), available: gb(r.available_mb ?? 0) });
  };
}

/** A face that says whether this server can run a model, and why on hover, focus or touch. */
export function RatingFace({ assessment }: { assessment: Assessment }) {
  const t = useTranslations("settings.localModels.rating");
  const say = useReason();
  const { icon: Icon, color } = FACES[assessment.rating];
  const why = assessment.reasons.map(say).filter((x): x is string => x !== null);
  return (
    <Tooltip
      multiline
      w="max-content"
      maw={300}
      events={{ hover: true, focus: true, touch: true }}
      label={
        <span className="flex flex-col gap-1">
          <b>{t(assessment.rating)}</b>
          {why.map((w) => (
            <span key={w}>{w}</span>
          ))}
          <span className="opacity-80">{t("estimate")}</span>
        </span>
      }
    >
      <span
        role="img"
        tabIndex={0}
        aria-label={[t(assessment.rating), ...why].join(" ")}
        data-rating={assessment.rating}
        className={`inline-flex rounded-full ${color}`}
      >
        <Icon size={22} stroke={1.7} aria-hidden="true" />
      </span>
    </Tooltip>
  );
}

/** What a model is for, each with its icon. */
export function Uses({ uses }: { uses: readonly LocalModelUse[] }) {
  const t = useTranslations("settings.localModels");
  return (
    <ul className="m-0 flex list-none flex-wrap gap-1.5 p-0" aria-label={t("usesLabel")}>
      {uses.map((u) => {
        const Icon = LOCAL_USE_ICONS[u];
        return (
          <li
            key={u}
            className="inline-flex items-center gap-1 rounded-md bg-surface-2 px-1.5 py-0.5 text-[11px] text-muted"
          >
            <Icon size={12} stroke={1.8} aria-hidden="true" />
            {t(`uses.${u}.name`)}
          </li>
        );
      })}
    </ul>
  );
}
