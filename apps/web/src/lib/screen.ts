import { useSyncExternalStore } from "react";

/**
 * A phone, upright or on its side: too narrow, or too low, for a page around what is read. The styles say
 * the same with `max-width: 639px` and the variant `low` (globals.css).
 */
export const LOW = "(max-height: 480px)";
export const PHONE = `(max-width: 639px), ${LOW}`;

const follow = (told: () => void) => {
  const media = window.matchMedia(PHONE);
  media.addEventListener("change", told);
  return () => media.removeEventListener("change", told);
};
/** Whether this is a phone. The server does not know: its page is the one of a wide screen until it runs. */
export const usePhone = () =>
  useSyncExternalStore(
    follow,
    () => window.matchMedia(PHONE).matches,
    () => false,
  );
