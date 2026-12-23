"use client";

import { Checkbox } from "@mantine/core";
import {
  IconAlertTriangle,
  IconBolt,
  IconBrain,
  IconChecklist,
  IconFiles,
  IconMessages,
  IconSchool,
  IconShieldOff,
  IconUsers,
  IconVault,
  type Icon,
} from "@tabler/icons-react";
import { inUnit } from "@bragnan/client/measure";
import { useFormatter, useTranslations } from "next-intl";
import type { ImportCard, ImportPlace } from "@/lib/importCards";
import { useUi } from "@/lib/store";

const LOOK: Record<ImportPlace, { icon: Icon; tint: string }> = {
  memory: { icon: IconBrain, tint: "var(--mantine-color-grape-filled)" },
  conversations: { icon: IconMessages, tint: "var(--mantine-color-blue-filled)" },
  people: { icon: IconUsers, tint: "var(--mantine-color-pink-filled)" },
  automations: { icon: IconBolt, tint: "var(--mantine-color-orange-filled)" },
  tasks: { icon: IconChecklist, tint: "var(--mantine-color-teal-filled)" },
  vault: { icon: IconVault, tint: "var(--mantine-color-indigo-filled)" },
  skills: { icon: IconSchool, tint: "var(--mantine-color-cyan-filled)" },
  files: { icon: IconFiles, tint: "var(--mantine-color-violet-filled)" },
  behind: { icon: IconShieldOff, tint: "var(--muted)" },
};

/** 120 bytes, 34 kB, 5.2 MB. */
export function useFileSize() {
  const format = useFormatter();
  return (bytes: number) => {
    const { value, unit } = inUnit(bytes);
    return format.number(value, { style: "unit", unit, maximumFractionDigits: 1 });
  };
}

/** What an import brings and where each thing goes, a card each: its number first. */
export function ImportCards({
  cards,
  done = false,
  open,
  onOpen,
  chosen,
  onChoose,
}: {
  cards: ImportCard[];
  /** It is in Bragnan: a card opens its place. Before, it opens the list of what it holds. */
  done?: boolean;
  open?: ImportPlace | null;
  onOpen: (place: ImportPlace) => void;
  /** Before it is imported, what comes: some of it, all of it, or nothing. Not for a card without a choice. */
  chosen?: (place: ImportPlace) => boolean | "some" | null;
  onChoose?: (place: ImportPlace, on: boolean) => void;
}) {
  const t = useTranslations("agentImports.cards");
  const format = useFormatter();
  const size = useFileSize();
  const go = useUi((s) => s.go);

  const second = ({ place, more, count }: ImportCard) =>
    [
      place === "people" && count === null && t("peopleLater"),
      more.messages ? t("messages", { count: more.messages }) : null,
      more.background ? t("background", { count: more.background }) : null,
      more.projects ? t("projects", { count: more.projects }) : null,
      more.bytes ? size(more.bytes) : null,
      t(`${done ? "there" : "goes"}.${place}`),
    ]
      .filter(Boolean)
      .join(" · ");

  return (
    <ul className="m-0 grid list-none grid-cols-2 gap-3 p-0 sm:grid-cols-[repeat(auto-fill,minmax(180px,1fr))]">
      {cards.map((c) => {
        const { icon: Mark, tint } = LOOK[c.place];
        const leads = done && c.route;
        const comes = chosen?.(c.place) ?? null;
        const shade = comes === false ? "var(--muted)" : tint;
        return (
          <li key={c.place} className="relative flex min-w-0">
            <button
              type="button"
              data-testid={`import-card-${c.place}`}
              aria-expanded={leads ? undefined : open === c.place}
              onClick={() => (leads && c.route ? go(c.route) : onOpen(c.place))}
              className={`flex w-full min-w-0 cursor-pointer flex-col gap-2 rounded-2xl border bg-surface p-3 text-start transition-colors hover:border-accent ${
                open === c.place ? "border-accent" : "border-line"
              } ${comes === false ? "border-dashed" : ""}`}
            >
              <span className="flex w-full items-center justify-between gap-2">
                <span
                  className="flex size-9 shrink-0 items-center justify-center rounded-xl"
                  style={{ color: shade, background: `color-mix(in srgb, ${shade} 16%, transparent)` }}
                >
                  <Mark size={20} aria-hidden="true" />
                </span>
                {c.short ? (
                  <IconAlertTriangle size={18} className="text-warn" role="img" aria-label={t("short")} />
                ) : null}
              </span>
              <span className="flex min-w-0 flex-col">
                <b className="text-2xl font-semibold leading-tight tabular-nums text-ink">
                  {c.count === null ? "…" : format.number(c.count)}
                </b>
                <span className="text-[13px] font-medium text-ink">{t(`names.${c.place}`)}</span>
                <small className="mt-0.5 text-[11px] text-muted">{second(c)}</small>
              </span>
            </button>
            {comes !== null && (
              // Beside the button, not in it: ticking does not open the card.
              <Checkbox
                className="absolute end-1 top-1"
                classNames={{ body: "p-2.5" }}
                size="sm"
                checked={comes === true}
                indeterminate={comes === "some"}
                onChange={(e) => onChoose?.(c.place, e.currentTarget.checked)}
                aria-label={t("choose", { what: t(`names.${c.place}`) })}
              />
            )}
          </li>
        );
      })}
    </ul>
  );
}
