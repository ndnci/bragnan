/** A touch on a widget begins something here: writing, a picture, or talking (ADR-0220). */
import { useEffect, useEffectEvent } from "react";
import { useLocalSearchParams, useRouter } from "expo-router";
import { glance } from ".";
import { startOf, type Start } from "./look";

/** `ready`: what it begins with is known, such as the voice this person uses. */
export function useStart(ready: boolean, begin: (start: Start) => void) {
  const { start, key } = useLocalSearchParams<{ start?: string; key?: string }>();
  const router = useRouter();
  const go = useEffectEvent(() => {
    const wanted = startOf(start, key, glance?.key());
    // Once: coming back to this screen does not begin it again.
    router.setParams({ start: undefined, key: undefined });
    if (wanted) begin(wanted);
  });
  useEffect(() => {
    if (!start || !ready) return;
    // The screen is there first: a keyboard or a camera asked for before that does not open.
    const soon = setTimeout(go, 300);
    return () => clearTimeout(soon);
  }, [start, key, ready]);
}
