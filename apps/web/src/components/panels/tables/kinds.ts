import {
  IconAbc,
  IconAlignLeft,
  IconAt,
  IconCalendar,
  IconCalendarTime,
  IconCheckbox,
  IconChecklist,
  IconCircleDot,
  IconCoin,
  IconFile,
  IconHash,
  IconLink,
  IconMathFunction,
  IconPhone,
  IconTableShortcut,
  IconTags,
  IconUser,
  type Icon,
} from "@tabler/icons-react";
import type { FieldKind } from "@/lib/tables";

export const KIND_ICONS: Record<FieldKind, Icon> = {
  text: IconAbc,
  long_text: IconAlignLeft,
  number: IconHash,
  money: IconCoin,
  checkbox: IconCheckbox,
  date: IconCalendar,
  date_time: IconCalendarTime,
  choice: IconCircleDot,
  tags: IconTags,
  url: IconLink,
  email: IconAt,
  phone: IconPhone,
  person: IconUser,
  file: IconFile,
  row: IconTableShortcut,
  task: IconChecklist,
  formula: IconMathFunction,
};

/** The kinds of columns, by what they are for, as the list shows them. */
export const KIND_GROUPS = {
  words: ["text", "long_text", "url", "email", "phone"],
  numbers: ["number", "money", "formula"],
  states: ["choice", "tags", "checkbox"],
  moments: ["date", "date_time"],
  links: ["person", "file", "row", "task"],
} as const satisfies Record<string, readonly FieldKind[]>;

export const isNumber = (kind: FieldKind) => kind === "number" || kind === "money" || kind === "formula";

/** A column whose rows can be put in groups: one per value. */
export const canGroup = (kind: FieldKind) => kind === "choice" || kind === "checkbox";

/** Two rows can be told apart by it (`Kind::can_be_unique`). */
export const canBeUnique = (kind: FieldKind) =>
  kind === "text" ||
  kind === "url" ||
  kind === "email" ||
  kind === "phone" ||
  kind === "number" ||
  kind === "date";
