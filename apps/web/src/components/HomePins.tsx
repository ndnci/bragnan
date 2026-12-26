"use client";

import { UnstyledButton } from "@mantine/core";
import { useFormatter, useTranslations } from "next-intl";
import { useCssSize } from "@/lib/cssSize";
import { useOffered } from "@/lib/access";
import { useUi } from "@/lib/store";
import { useTablePins, type Pin } from "@/lib/tables";
import { useNumbers } from "./panels/tables/CellView";
import { TableMark } from "./panels/tables/TableMark";

/** An automation may fill a table while the home screen is looked at. */
const AGAIN = 60_000;

/** The tables and views the person keeps under the greeting, with the number each comes to (ADR-0182). */
export function HomePins() {
  const t = useTranslations("tables");
  const offered = useOffered("tables");
  const pins = useTablePins(offered, AGAIN).data ?? [];
  const menuOpen = useUi((s) => s.menuOpen);
  const go = useUi((s) => s.go);
  const format = useFormatter();
  const number = useNumbers();
  const room = useCssSize("--home-pins", "offsetHeight");
  // The open menu needs the whole circle, and a click that misses one of its places opens nothing here.
  if (!offered || menuOpen || pins.length === 0) return null;
  const says = ({ count, measured }: Pin) =>
    measured
      ? typeof measured.value === "number"
        ? number(measured, measured.value)
        : "–"
      : format.number(count);
  return (
    <div ref={room} className="first-talk max-w-full pt-4">
      <ul
        aria-label={t("pins.title")}
        className="m-0 flex max-w-[640px] list-none flex-wrap justify-center gap-2 p-0 max-sm:flex-nowrap max-sm:justify-start max-sm:overflow-x-auto max-sm:pb-1"
      >
        {pins.map((p) => (
          <li key={`${p.table_id}/${p.view_id ?? ""}`} className="shrink-0">
            <UnstyledButton
              data-testid="home-pin"
              className="flex! max-w-[260px] items-center gap-2 rounded-full border border-line bg-surface py-1 ps-1 pe-3.5 text-sm transition-colors hover:border-[var(--accent)]"
              aria-label={t("pins.open", { name: p.name, table: p.table_name, count: says(p) })}
              onClick={() => go({ panel: "tables", table: p.table_id, view: p.view_id ?? undefined })}
            >
              <TableMark table={{ icon: p.icon, color: p.color }} size={28} />
              <span className="min-w-0 truncate" dir="auto">
                {p.name}
              </span>
              <strong className="shrink-0 font-semibold tabular-nums">{says(p)}</strong>
            </UnstyledButton>
          </li>
        ))}
      </ul>
    </div>
  );
}
