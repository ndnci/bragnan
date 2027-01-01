/** Where this phone is, for the map of a page (ADR-0288). It stays on the phone: nothing here sends it. */
import { useCallback, useEffect, useState } from "react";
import { requireOptionalNativeModule } from "expo";

type Location = typeof import("expo-location");

export interface Where {
  lat: number;
  lng: number;
}
/** `asks`: the person has not said yes yet. `late`: it was allowed, and nothing came. */
export type WhereState = "off" | "asks" | "waits" | "here" | "refused" | "late";

/** An app without this part has no position to give. */
const location = (): Location | null =>
  requireOptionalNativeModule("ExpoLocation") ? (require("expo-location") as Location) : null;

/** Metres it moves before the map is told. */
const STEP = 10;

/** Followed while the map is on screen, once the person said yes. */
export function useWhere(on: boolean): { at: Where | null; state: WhereState; ask: () => void } {
  const [at, setAt] = useState<Where | null>(null);
  const [state, setState] = useState<Exclude<WhereState, "off">>("asks");
  const [allowed, setAllowed] = useState(false);

  // Allowed another day: the phone does not ask again, and neither does the page.
  useEffect(() => {
    if (!on) return;
    let here = true;
    void location()
      ?.getForegroundPermissionsAsync()
      .then(
        (p) => here && p.granted && setAllowed(true),
        () => undefined,
      );
    return () => {
      here = false;
    };
  }, [on]);

  useEffect(() => {
    const gives = location();
    if (!on || !allowed || !gives) return;
    let here = true;
    let stop: (() => void) | undefined;
    gives
      .watchPositionAsync({ accuracy: gives.Accuracy.Balanced, distanceInterval: STEP }, ({ coords }) => {
        if (!here) return;
        setAt({ lat: coords.latitude, lng: coords.longitude });
        setState("here");
      })
      .then(
        (watch) => {
          if (here) stop = () => watch.remove();
          else watch.remove();
        },
        () => here && setState("late"),
      );
    return () => {
      here = false;
      stop?.();
    };
  }, [on, allowed]);

  const ask = useCallback(() => {
    const gives = location();
    if (!gives) return setState("refused");
    setState("waits");
    gives.requestForegroundPermissionsAsync().then(
      (p) => (p.granted ? setAllowed(true) : setState("refused")),
      () => setState("late"),
    );
  }, []);
  // A position that came stays on the map when the one after it is late.
  return { at: on ? at : null, state: !on ? "off" : at && state === "late" ? "here" : state, ask };
}
