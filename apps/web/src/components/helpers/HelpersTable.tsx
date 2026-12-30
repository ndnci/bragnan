"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { DisabledReason } from "@/components/Explain";
import { IconPlayerStop } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import type { RequestHelper } from "@/lib/api";
import { formatMoney } from "@bragnan/client/money";
import { moodOf } from "./corona";
import { useHelperLine, useHelperName, useSpent } from "./words";

/** The helpers one under the other, with what each used. */
export function HelpersTable({
  helpers,
  currency,
  stopping,
  onOpen,
  onStop,
}: {
  helpers: readonly RequestHelper[];
  currency: string | null;
  /** The one being stopped from here. */
  stopping: string | null;
  onOpen: (id: string) => void;
  onStop: (helper: RequestHelper) => void;
}) {
  const t = useTranslations("helpers");
  const format = useFormatter();
  const name = useHelperName();
  const line = useHelperLine();
  const spent = useSpent();
  const compact = (n: number) => format.number(n, { notation: "compact", maximumFractionDigits: 1 });
  const head = "whitespace-nowrap px-3 py-2 text-start text-xs font-medium text-muted";
  const cell = "whitespace-nowrap px-3 py-2 align-middle text-muted tabular-nums max-sm:hidden";
  return (
    <div className="overflow-x-auto rounded-xl border border-line">
      <table className="w-full border-collapse text-sm max-sm:table-fixed" data-testid="helpers-table">
        <caption className="sr-only">{t("title")}</caption>
        <thead className="max-sm:hidden">
          <tr className="border-b border-line bg-surface">
            {(["helper", "actions", "context", "tokens", "cost", "time"] as const).map((c) => (
              <th key={c} scope="col" className={head}>
                {c === "context" ? (
                  <Tooltip label={t("contextInfo")} multiline maw={260}>
                    <span tabIndex={0}>{t(`columns.${c}`)}</span>
                  </Tooltip>
                ) : (
                  t(`columns.${c}`)
                )}
              </th>
            ))}
            <th scope="col" className={head}>
              <span className="sr-only">{t("stop")}</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {helpers.map((h) => {
            const mood = moodOf(h.status);
            const live = mood === "works" || mood === "waits";
            return (
              <tr
                key={h.id}
                className="cursor-pointer border-b border-line last:border-b-0 hover:bg-surface"
                onClick={() => onOpen(h.id)}
              >
                <td className="px-3 py-2">
                  <button
                    type="button"
                    className="flex w-full max-w-[360px] cursor-pointer items-center gap-2.5 border-0 bg-transparent p-0 text-start"
                    onClick={(e) => {
                      e.stopPropagation();
                      onOpen(h.id);
                    }}
                  >
                    <span className="helpers-dot" data-mood={mood} aria-hidden="true" />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate font-medium text-ink" dir="auto">
                        {name(h)}
                      </span>
                      <span className="block truncate text-xs text-muted">{line(h)}</span>
                    </span>
                  </button>
                </td>
                <td className={cell}>{format.number(h.actions)}</td>
                <td className={cell}>{h.context_tokens > 0 ? compact(h.context_tokens) : "—"}</td>
                <td className={cell}>{h.tokens > 0 ? compact(h.tokens) : "—"}</td>
                <td className={cell}>
                  {currency && h.cost_micros > 0 ? formatMoney(format, h.cost_micros, currency) : "—"}
                </td>
                <td className={cell}>{spent(h.elapsed_ms)}</td>
                <td className="w-12 px-2 py-2 text-end">
                  {live && (
                    <DisabledReason reason={h.cancel_requested ? t("line.stopping") : null}>
                      <Tooltip label={t("stop")}>
                        <ActionIcon
                          variant="subtle"
                          color="red"
                          aria-label={t("stopOf", { name: name(h) })}
                          data-does={t("stop")}
                          loading={stopping === h.id}
                          disabled={h.cancel_requested}
                          onClick={(e) => {
                            e.stopPropagation();
                            onStop(h);
                          }}
                        >
                          <IconPlayerStop size={16} aria-hidden="true" />
                        </ActionIcon>
                      </Tooltip>
                    </DisabledReason>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
