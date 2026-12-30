import type { Schemas } from "@bragnan/sdk";

/** A field a person adds to an item of the vault, as it is being written. */
export type ExtraRow = {
  key: string;
  /** The field as the item has it; none for a new one. */
  id?: string;
  /** The server already holds a value, used when none is written here. */
  kept: boolean;
  label: string;
  value: string;
};

let made = 0;
export const newRow = (): ExtraRow => ({ key: `new-${++made}`, kept: false, label: "", value: "" });

export const extraRows = (names: Schemas["VaultFieldName"][]): ExtraRow[] =>
  names.map((n) => ({ key: n.id, id: n.id, kept: true, label: n.label, value: "" }));

/** What the server takes, without the lines nothing was written in. */
export const writtenRows = (rows: ExtraRow[]) =>
  rows.filter((r) => r.kept || r.label.trim() || r.value.trim());

export const extraToSend = (rows: ExtraRow[]): Schemas["VaultFieldInput"][] =>
  rows.map((r) => ({ id: r.id, label: r.label, value: r.value.trim() ? r.value : undefined }));

/** Whether the fields are still those of the item: they are not sent again for nothing. */
export const sameExtra = (rows: ExtraRow[], names: Schemas["VaultFieldName"][]): boolean =>
  rows.length === names.length &&
  rows.every((r, i) => r.id === names[i]!.id && r.label === names[i]!.label && !r.value.trim());
