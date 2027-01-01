import { useCallback, useEffect, useState } from "react";

export interface Where {
  lat: number;
  lng: number;
}
/** `asks`: the person has not said yes yet. `late`: it was allowed, and nothing came. */
export type WhereState = "off" | "asks" | "waits" | "here" | "refused" | "insecure" | "late";

/** Where this device is, followed while it is on screen. It stays in the browser: nothing here sends it (ADR-0288). */
export function useWhere(on: boolean): { at: Where | null; state: WhereState; ask: () => void } {
  const [at, setAt] = useState<Where | null>(null);
  const [state, setState] = useState<Exclude<WhereState, "off">>("asks");
  const [asked, setAsked] = useState(false);

  // Allowed another day: the browser does not ask again, and neither does the page.
  useEffect(() => {
    if (!on || !("permissions" in navigator)) return;
    let here = true;
    void navigator.permissions.query({ name: "geolocation" }).then(
      (p) => here && p.state === "granted" && setAsked(true),
      () => undefined,
    );
    return () => {
      here = false;
    };
  }, [on]);

  useEffect(() => {
    if (!on || !asked) return;
    const watch = navigator.geolocation.watchPosition(
      ({ coords }) => {
        setAt({ lat: coords.latitude, lng: coords.longitude });
        setState("here");
      },
      (e) => setState(e.code === e.PERMISSION_DENIED ? "refused" : "late"),
      { enableHighAccuracy: true, maximumAge: 15_000, timeout: 30_000 },
    );
    return () => navigator.geolocation.clearWatch(watch);
  }, [on, asked]);

  const ask = useCallback(() => {
    if (!window.isSecureContext || !("geolocation" in navigator)) return setState("insecure");
    setState("waits");
    setAsked(true);
  }, []);
  // A position that came stays on the map when the one after it is late.
  return { at: on ? at : null, state: !on ? "off" : at && state === "late" ? "here" : state, ask };
}
