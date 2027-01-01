import { ofKinds, partFields } from "@bragnan/client/tableChart";
import type { Field, FieldKind, View } from "./tables";

export { chosenField } from "@bragnan/client/tableChart";

/** How the rows of a table are shown (`ViewKind`, `crates/tables/src/views.rs`). */
export type Look = View["kind"];
export const LOOKS = ["grid", "columns", "calendar", "chart"] as const satisfies readonly Look[];

/** One lane per value: a choice, or a box ticked or not. */
const LANES: readonly FieldKind[] = ["choice", "checkbox"];
const DAYS: readonly FieldKind[] = ["date", "date_time"];
export const laneFields = (fields: readonly Field[]) => ofKinds(fields, LANES);
export const dayFields = (fields: readonly Field[]) => ofKinds(fields, DAYS);

/** Why a table cannot be shown this way: the column it lacks. */
export function lacks(look: Look, fields: readonly Field[]): "choice" | "date" | "part" | null {
  if (look === "columns" && laneFields(fields).length === 0) return "choice";
  if (look === "calendar" && dayFields(fields).length === 0) return "date";
  if (look === "chart" && partFields(fields).length === 0) return "part";
  return null;
}
