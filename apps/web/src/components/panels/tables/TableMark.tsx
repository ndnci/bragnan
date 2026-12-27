"use client";

import { IconTable } from "@tabler/icons-react";
import type { DataTable } from "@/lib/tables";
import { SYMBOLS } from "@/lib/workspaces";
import { mantineColor } from "../tasks/meta";

/** The mark of a table: its symbol, in its colour. */
export function TableMark({ table, size = 36 }: { table: Pick<DataTable, "icon" | "color">; size?: number }) {
  const Icon = (table.icon && SYMBOLS[table.icon]) || IconTable;
  const color = mantineColor(table.color);
  return (
    <span
      className="grid shrink-0 place-items-center rounded-xl"
      style={{
        width: size,
        height: size,
        background: `var(--mantine-color-${color}-light)`,
        color: `var(--mantine-color-${color}-light-color)`,
      }}
      aria-hidden="true"
    >
      <Icon size={size * 0.52} stroke={1.6} />
    </span>
  );
}
