/** What a widget takes from the data of its page (ADR-0285): the names of an answer, a place, a day. */
import { useCallback, useMemo, type ReactNode } from "react";
import { useTranslations } from "use-intl";
import type { Scope } from "@bragnan/client/formula";
import type { TileConfig } from "@bragnan/client/pages";
import { placeOf, scopeOf } from "@bragnan/client/values";
import { Note } from "../kit";
import { usePageData } from "./data";

/** What the formulas and the controls of an answer follow, by name, and how a control changes it. */
export function Followed({
  names,
  children,
}: {
  names?: readonly string[];
  children: (given: Scope, change: (name: string, worth: number) => void) => ReactNode;
}) {
  const { values, change } = usePageData();
  const given = useMemo(() => scopeOf(values, names ?? []), [values, names]);
  const set = useCallback(
    (name: string, worth: number) => {
      const v = values.find((x) => x.name === name);
      if (!change || !v || v.source || v.access === "see") return;
      if (v.kind === "number") change(v.id, worth);
      if (v.kind === "switch") change(v.id, worth !== 0);
    },
    [values, change],
  );
  return children(given, set);
}

/** It follows data that says nothing yet: which one, when it is there to be filled in. */
function Waits({ on }: { on?: string }) {
  const t = useTranslations("shared.pages.data");
  const { values } = usePageData();
  const empty = values.find((v) => v.name === on && !v.source && v.value == null);
  return <Note>{empty?.label ? t("toFill", { label: empty.label }) : t("waits")}</Note>;
}

/** The place of a widget: its own, or that of a value it follows. */
export function PlaceOf({
  config,
  children,
}: {
  config: TileConfig;
  children: (config: TileConfig) => ReactNode;
}) {
  const { values } = usePageData();
  if (!config.place_value) return children(config);
  const place = placeOf(values.find((v) => v.name === config.place_value)?.value);
  return place ? (
    children({ unit: config.unit, place: place.name, lat: place.lat, lon: place.lon })
  ) : (
    <Waits on={config.place_value} />
  );
}

/** The day of a widget: its own, or that of a value it follows. */
export function DayOf({ config, children }: { config: TileConfig; children: (day: string) => ReactNode }) {
  const { values } = usePageData();
  const followed = values.find((v) => v.name === config.day_value)?.value;
  const day = config.day_value ? (typeof followed === "string" ? followed : null) : (config.day ?? null);
  return day ? children(day) : <Waits on={config.day_value} />;
}
