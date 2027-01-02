/** What the widgets of a page show, chosen (ADR-0260): the same fields as on the web. */
import { useState } from "react";
import { StyleSheet, View } from "react-native";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useLocale, useTranslations } from "use-intl";
import {
  isSceneFile,
  LONGEST_TIMER,
  MOST_LINKS,
  siteAddress,
  WEEK_DAYS,
  whenOf,
  WHENS,
  type TileConfig,
  type TileKind,
  type TileLink,
} from "@bragnan/client/pages";
import { isAsking } from "@bragnan/client/asking";
import { PICTURE_TYPES } from "@bragnan/client/pagePicture";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { ChooseFile } from "../files/Choose";
import { Actions, Button, Field, IconButton, Label, Note, Notice } from "../kit";
import { Pick, PickDate, PickFound } from "../Pick";
import { Picture } from "../pictures";
import { Segments } from "../Segments";
import { useTables } from "./looks";

export interface Part {
  config: TileConfig;
  onChange: (config: TileConfig) => void;
}

/** A place found by its name, never typed as it is. */
export function FindPlace({
  label,
  value,
  streets = false,
  onPick,
}: {
  label: string;
  /** The name of the one that is chosen. */
  value: string;
  /** Addresses and places too, not only cities: for a map. */
  streets?: boolean;
  onPick: (place: { name: string; lat: number; lon: number }) => void;
}) {
  const t = useTranslations("shared.pages.tile");
  const failure = useFailure();
  const locale = useLocale();
  const api = useApi();
  const { instance } = useApp();
  const [q, setQ] = useState("");
  const found = useQuery({
    queryKey: ["weather", instance?.id, "places", q, locale],
    enabled: q.length >= 2,
    staleTime: Infinity,
    placeholderData: keepPreviousData,
    queryFn: () => unwrap(api.GET("/api/v1/weather/places", { params: { query: { q, language: locale } } })),
  });
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) }).data;
  /** What was asked of OpenStreetMap, until something else is typed. */
  const [asked, setAsked] = useState<string | null>(null);
  const more = useQuery({
    queryKey: ["places", instance?.id, asked],
    enabled: asked !== null,
    staleTime: Infinity,
    retry: false,
    queryFn: () => unwrap(api.GET("/api/v1/places", { params: { query: { q: asked ?? "" } } })),
  });
  const key = (p: { lat: number; lon: number }) => `${p.lat}/${p.lon}`;
  const places = (q.length >= 2 ? (found.data ?? []) : []).filter(
    (p, i, all) => all.findIndex((o) => key(o) === key(p)) === i,
  );
  const addresses = asked && asked === q ? (more.data ?? []) : [];
  return (
    <PickFound
      label={label}
      value={value}
      searching={q.length >= 2 && (isAsking(found) || (asked === q && isAsking(more)))}
      more={
        streets && !!me?.features?.includes("maps") && q.length >= 2 && asked !== q
          ? { label: t("placeMore", { text: q }), run: () => setAsked(q) }
          : undefined
      }
      nothing={
        (more.isError && asked) || found.isError
          ? failure(more.error ?? found.error)
          : t(q.length < 2 ? "placeType" : "placeNone")
      }
      options={[
        ...addresses.map((p) => ({ value: key(p), label: p.name, note: p.address || undefined })),
        ...places
          .filter((p) => !addresses.some((a) => key(a) === key(p)))
          .map((p) => ({
            value: key(p),
            label: p.name,
            note: [p.region, p.country].filter(Boolean).join(", ") || undefined,
          })),
      ]}
      onSearch={setQ}
      onPick={(value) => {
        const p = [...addresses, ...places].find((o) => key(o) === value);
        if (p) onPick({ name: p.name, lat: p.lat, lon: p.lon });
      }}
    />
  );
}

/** Where the weather is wanted. */
export function PlaceField({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.tile");
  return (
    <View style={styles.field}>
      <Label>{t("place")}</Label>
      <FindPlace
        label={t("place")}
        value={config.place ?? ""}
        onPick={({ name, lat, lon }) =>
          onChange({ place: name, lat, lon, ...(config.unit ? { unit: config.unit } : null) })
        }
      />
      <Note>{t("placeAbout")}</Note>
    </View>
  );
}

/** How the weather is written. */
export function DegreesField({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.tile");
  return (
    <Segments
      label={t("unit")}
      value={config.unit ?? "celsius"}
      options={[
        { value: "celsius", label: t("celsius") },
        { value: "fahrenheit", label: t("fahrenheit") },
      ]}
      onChange={(unit) => {
        const { unit: _, ...rest } = config;
        onChange(unit === "fahrenheit" ? { ...rest, unit } : rest);
      }}
    />
  );
}

/** The sites of a widget of shortcuts. */
export function LinkFields({
  links,
  onChange,
}: {
  links: TileLink[];
  onChange: (links: TileLink[]) => void;
}) {
  const t = useTranslations("shared.pages.tile");
  const change = (i: number, by: Partial<TileLink>) =>
    onChange(links.map((l, n) => (n === i ? { ...l, ...by } : l)));
  return (
    <View style={styles.field}>
      <Label>{t("links")}</Label>
      <Note>{t("linksAbout")}</Note>
      {links.map((l, i) => (
        <View key={i} style={styles.link}>
          <View style={styles.both}>
            <Field
              label={t("linkUrl", { n: i + 1 })}
              value={l.url}
              maxLength={2000}
              autoCapitalize="none"
              autoCorrect={false}
              keyboardType="url"
              placeholder="example.com"
              onChangeText={(url) => change(i, { url })}
            />
            {/* While it is typed, only what can no longer become an address is said to be wrong. */}
            {/\s/.test(l.url.trim()) && !siteAddress(l.url) && <Notice>{t("linkWrong")}</Notice>}
            <Field
              label={t("linkName", { n: i + 1 })}
              value={l.name}
              maxLength={80}
              onChangeText={(name) => change(i, { name })}
            />
          </View>
          <IconButton
            icon="trash"
            label={t("linkRemove", { n: i + 1 })}
            onPress={() =>
              onChange(links.length === 1 ? [{ name: "", url: "" }] : links.filter((_, n) => n !== i))
            }
          />
        </View>
      ))}
      {links.length < MOST_LINKS && (
        <Actions>
          <Button
            small
            kind="light"
            icon="plus"
            label={t("linkAdd")}
            onPress={() => onChange([...links, { name: "", url: "" }])}
          />
        </Actions>
      )}
    </View>
  );
}

export function DayField({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.tile");
  return (
    <View style={styles.field}>
      <Label>{t("day")}</Label>
      <PickDate label={t("day")} value={config.day ?? ""} onChange={(day) => onChange({ day })} />
      <Note>{t("dayAbout")}</Note>
    </View>
  );
}

/** Of a timer nobody set (`minutes` of the web app). */
const USUAL_MINUTES = 25;

export function MinutesField({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.tile");
  const [typed, setTyped] = useState(String(config.minutes ?? USUAL_MINUTES));
  return (
    <Field
      label={t("minutes")}
      value={typed}
      maxLength={String(LONGEST_TIMER).length}
      keyboardType="number-pad"
      onChangeText={(text) => {
        const digits = text.replace(/\D/g, "");
        const n = digits && Math.min(Math.max(Number(digits), 1), LONGEST_TIMER);
        setTyped(String(n));
        onChange(n ? { minutes: n } : {});
      }}
    />
  );
}

/** A picture of the files, or one of this phone. */
export function ImageField({
  config,
  onChange,
  behind = false,
}: Part & {
  /** For the back of a page, which shows it in small itself. */
  behind?: boolean;
}) {
  const t = useTranslations("shared.pages.tile");
  const tb = useTranslations("shared.pages.behind");
  const [name, setName] = useState("");
  const id = config.file_id;
  return (
    <View style={styles.field}>
      <ChooseFile
        value={id}
        label={t(behind ? "imageChoose" : "image")}
        said={!behind}
        about={behind ? tb("about") : t("imageAbout")}
        nothing={t("imageChoose")}
        bring="photos"
        fits={(mime) => (behind ? PICTURE_TYPES.includes(mime) : mime.startsWith("image/"))}
        onChange={(file_id, called) => {
          setName(called);
          onChange({ file_id });
        }}
      />
      {id && !behind && <Picture key={id} picture={{ file: id, caption: name }} small />}
    </View>
  );
}

/** What a 3D object of a page is made from. */
export function SceneField({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.tile");
  return (
    <ChooseFile
      value={config.file_id}
      label={t("scene")}
      about={t("sceneAbout")}
      nothing={t("sceneChoose")}
      bring="files"
      fits={isSceneFile}
      onChange={(file_id) => onChange({ file_id })}
    />
  );
}

/** The table a widget shows, and one of its views. `label` when it is only a part of the widget: then it may have none. */
export function TableFields({
  label,
  config,
  writes = false,
  onChange,
}: Part & {
  label?: string;
  /** Rows are added to it: only a table the person can change, and no view of it. */
  writes?: boolean;
}) {
  const t = useTranslations("shared.pages.tile");
  const api = useApi();
  const { instance } = useApp();
  const tables = useTables();
  const id = config.table_id;
  const table = useQuery({
    queryKey: ["tables", instance?.id, id],
    enabled: !!id,
    queryFn: () => unwrap(api.GET("/api/v1/tables/{id}", { params: { path: { id: id! } } })),
  });
  const views = writes ? [] : (table.data?.views ?? []);
  const offered = tables.data?.filter((x) => !writes || x.can_edit);
  return (
    <>
      <Pick
        titled
        label={label ?? t("table")}
        options={[
          ...(label ? [{ value: "", label: t("tableNone") }] : []),
          ...(offered ?? []).map((x) => ({
            value: x.id,
            label: x.name,
            note: x.description ?? undefined,
          })),
        ]}
        chosen={id ? [id] : label ? [""] : []}
        onChange={([one]) => onChange(one ? { table_id: one } : {})}
      />
      {offered?.length === 0 && <Note>{t("noTable")}</Note>}
      {views.length > 0 && (
        <Pick
          titled
          label={t("view")}
          options={[
            { value: "", label: t("viewAll") },
            ...views.map((v) => ({ value: v.id, label: v.name })),
          ]}
          chosen={[config.view_id ?? ""]}
          onChange={([one]) =>
            onChange({
              table_id: id,
              ...(one && { view_id: one }),
              ...(config.where && { where: config.where }),
            })
          }
        />
      )}
    </>
  );
}

const styles = StyleSheet.create({
  field: { gap: 6 },
  link: { flexDirection: "row", alignItems: "center", gap: 6 },
  both: { flex: 1, gap: 6 },
});

/** The days that tasks or the calendar keep to. */
export function WhenField({ kind, config, onChange }: Part & { kind: TileKind }) {
  const t = useTranslations("shared.pages");
  const { when: _, ...rest } = config;
  // The calendar shows a week by itself.
  const usual = kind === "agenda" ? "week" : "all";
  const choices = kind === "agenda" ? WHENS : (["all", ...WHENS] as const);
  return (
    <View style={{ gap: 6 }}>
      <Pick
        titled
        label={t("tile.when")}
        options={choices.map((w) => ({ value: w, label: t(`when.${w}`, { days: WEEK_DAYS }) }))}
        chosen={[whenOf(config) ?? usual]}
        onChange={([when]) => onChange(when && when !== usual ? { ...rest, when } : rest)}
      />
      <Note>{t(kind === "tasks" ? "tile.whenTasks" : "tile.whenAgenda")}</Note>
    </View>
  );
}
