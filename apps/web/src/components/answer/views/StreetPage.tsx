"use client";

import { useComputedColorScheme } from "@mantine/core";
import { newsOf, PAGE, PATIENCE_MS, type Order, type Spot } from "@bragnan/maps";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useEffectEvent, useMemo, useRef, useState } from "react";
import { BASE } from "@/lib/history";

const spotOf = (written: string | null) => (written ? (JSON.parse(written) as Spot) : null);

/**
 * The streets, in a page of their own (ADR-0280): what draws them is read only then, and only that page may ask the service
 * they come from.
 */
export function StreetPage({
  title,
  points,
  here,
  way,
  chosen,
  onChoose,
  onFail,
}: {
  title: string;
  points: Spot[];
  /** Where the person is, on a page that shows it. */
  here?: Spot;
  way: boolean;
  chosen?: number;
  onChoose: (point: number) => void;
  onFail: () => void;
}) {
  const tm = useTranslations("views.places");
  const language = useLocale();
  const dark = useComputedColorScheme("light") === "dark";
  const frame = useRef<HTMLIFrameElement>(null);
  const [ready, setReady] = useState(false);
  // An answer being written makes new points of the same places again and again.
  const spots = JSON.stringify(points.map(({ lat, lng, label }) => ({ lat, lng, label })));
  const at = here ? JSON.stringify(here) : null;
  const words = useMemo(
    () => ({
      "Map.Title": title,
      "NavigationControl.ZoomIn": tm("closer"),
      "NavigationControl.ZoomOut": tm("farther"),
      "FullscreenControl.Enter": tm("whole"),
      "FullscreenControl.Exit": tm("notWhole"),
      "CooperativeGesturesHandler.WindowsHelpText": tm("wheel", { key: "Ctrl" }),
      "CooperativeGesturesHandler.MacHelpText": tm("wheel", { key: "⌘" }),
      "CooperativeGesturesHandler.MobileHelpText": tm("fingers"),
    }),
    [title, tm],
  );
  const tell = (order: Order) => frame.current?.contentWindow?.postMessage(order, window.location.origin);
  const heard = useEffectEvent((e: MessageEvent) => {
    if (e.source !== frame.current?.contentWindow || e.origin !== window.location.origin) return;
    const said = newsOf(e.data);
    if (said?.news === "ready") setReady(true);
    else if (said?.news === "failed") onFail();
    else if (said?.news === "chosen") onChoose(said.point);
  });

  useEffect(() => {
    const listen = (e: MessageEvent) => heard(e);
    window.addEventListener("message", listen);
    return () => window.removeEventListener("message", listen);
  }, []);
  const late = useEffectEvent(onFail);
  useEffect(() => {
    if (ready) return;
    const over = window.setTimeout(late, PATIENCE_MS);
    return () => window.clearTimeout(over);
  }, [ready]);
  const standing = useEffectEvent(() => at);
  useEffect(() => {
    if (ready)
      tell({
        show: { points: JSON.parse(spots) as Spot[], here: spotOf(standing()), way, dark, language, words },
      });
  }, [ready, spots, way, dark, language, words]);
  useEffect(() => {
    if (ready) tell({ here: spotOf(at) });
  }, [ready, at]);
  useEffect(() => {
    if (ready && chosen !== undefined) tell({ go: chosen });
  }, [ready, chosen]);

  return (
    <iframe ref={frame} className="view-streets" src={`${BASE}${PAGE}`} title={title} allow="fullscreen" />
  );
}
