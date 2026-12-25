/** Requests deleted on this phone: a screen that stays open under the one where it was done lets go of them too. */
import { useEffect, useRef } from "react";

type Heard = (run: string) => void;
const heard = new Set<Heard>();

export const sayDeleted = (run: string) => heard.forEach((h) => h(run));

export function useDeleted(then: Heard) {
  const latest = useRef(then);
  useEffect(() => {
    latest.current = then;
  });
  useEffect(() => {
    const hear: Heard = (run) => latest.current(run);
    heard.add(hear);
    return () => void heard.delete(hear);
  }, []);
}
