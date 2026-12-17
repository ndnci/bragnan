/** The relationships offered for a person, kept in this order. Any other words can be typed. */
export const RELATIONSHIPS = [
  "partner",
  "spouse",
  "mother",
  "father",
  "brother",
  "sister",
  "son",
  "daughter",
  "grandmother",
  "grandfather",
  "uncle",
  "aunt",
  "cousin",
  "friend",
  "colleague",
  "manager",
  "client",
  "neighbour",
] as const;

type Translate = (key: string) => string;

/**
 * A relationship is stored in one language (the one the assistant also writes) and shown in the
 * reader's: a known one is translated, anything else is shown as it was written.
 */
export function relationshipLabel(value: string, t: Translate): string {
  const known = RELATIONSHIPS.find((r) => r === value.trim().toLowerCase());
  return known ? t(known) : value;
}

/** What is stored for the text of the field: the known relationship it names, or the text itself. */
export function relationshipValue(text: string, t: Translate): string {
  const typed = text.trim();
  return RELATIONSHIPS.find((r) => t(r).toLowerCase() === typed.toLowerCase()) ?? typed;
}
