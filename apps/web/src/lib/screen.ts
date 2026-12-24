/**
 * A phone, upright or on its side: too narrow, or too low, for a page around what is read. The styles say
 * the same with `max-width: 639px` and the variant `low` (globals.css).
 */
export const LOW = "(max-height: 480px)";
export const PHONE = `(max-width: 639px), ${LOW}`;
