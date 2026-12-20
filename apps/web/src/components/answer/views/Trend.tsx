"use client";

import "@mantine/charts/styles.layer.css";
import { Sparkline } from "@mantine/charts";

/** The way a figure went, small: its value and its change are written above. */
export function Trend({ values }: { values: number[] }) {
  return (
    <div aria-hidden="true" dir="ltr">
      <Sparkline h={34} data={values} color="var(--chart-1)" curveType="monotone" strokeWidth={2} />
    </div>
  );
}
