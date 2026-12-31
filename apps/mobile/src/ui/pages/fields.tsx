/** What the widgets of a page show, chosen (ADR-0260): the same fields as on the web. */
import { useState } from "react";
import { StyleSheet, View } from "react-native";
import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "use-intl";
import {
  LONGEST_TIMER,
  MOST_LINKS,
  siteAddress,
  type TileConfig,
  type TileLink,
} from "@bragnan/client/pages";
import { PICTURE_TYPES } from "@bragnan/client/pagePicture";
import { unwrap } from "@bragnan/sdk";
import { forget, pickPhotos, uploadFile } from "@/attach";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { Actions, Button, Field, IconButton, Label, Note, Notice } from "../kit";
import { PickDate, PickFound } from "../Pick";
import { Picture } from "../pictures";
import { Segments } from "../Segments";

export interface Part {
  config: TileConfig;
  onChange: (config: TileConfig) => void;
}

/** A place found by its name, never typed as it is. */
export function FindPlace({
  label,
  value,
  onPick,
}: {
  label: string;
  /** The name of the one that is chosen. */
  value: string;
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
  const key = (p: { lat: number; lon: number }) => `${p.lat}/${p.lon}`;
  const places = (q.length >= 2 ? (found.data ?? []) : []).filter(
    (p, i, all) => all.findIndex((o) => key(o) === key(p)) === i,
  );
  return (
    <PickFound
      label={label}
      value={value}
      nothing={found.isError ? failure(found.error) : t(q.length < 2 ? "placeType" : "placeNone")}
      options={places.map((p) => ({
        value: key(p),
        label: p.name,
        note: [p.region, p.country].filter(Boolean).join(", ") || undefined,
      }))}
      onSearch={setQ}
      onPick={(value) => {
        const p = places.find((o) => key(o) === value);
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

/** A picture of the files, or one of this phone, which goes there first. */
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
  const failure = useFailure();
  const api = useApi();
  const qc = useQueryClient();
  const { instance, session } = useApp();
  const [q, setQ] = useState("");
  const [name, setName] = useState("");
  const id = config.file_id;
  const query = q ? { q } : { recent: true };
  const found = useQuery({
    queryKey: ["files", instance?.id, "pictures", q],
    placeholderData: keepPreviousData,
    queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query } })),
  });
  const chosen = useQuery({
    queryKey: ["file", instance?.id, id, "name"],
    enabled: !!id && !name,
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}", { params: { path: { id: id! } } })),
  });
  const pictures = (found.data?.files ?? []).filter((f) =>
    behind ? PICTURE_TYPES.includes(f.mime) : f.mime.startsWith("image/"),
  );
  const send = useMutation({
    mutationFn: async () => {
      const picked = await pickPhotos();
      try {
        const file = picked.find((f) => f.type.startsWith("image/"));
        return file ? await uploadFile(session!, file, {}) : null;
      } finally {
        forget(picked);
      }
    },
    onSuccess: (file) => {
      if (!file) return;
      setName(file.name);
      onChange({ file_id: file.id });
      void qc.invalidateQueries({ queryKey: ["files"] });
    },
  });
  return (
    <View style={styles.field}>
      {!behind && <Label>{t("image")}</Label>}
      <PickFound
        label={t(behind ? "imageChoose" : "image")}
        value={id ? name || chosen.data?.name || "" : ""}
        nothing={found.isError ? failure(found.error) : t("imageNone")}
        options={pictures.map((f) => ({ value: f.id, label: f.name }))}
        onSearch={setQ}
        onPick={(file_id) => {
          setName(pictures.find((f) => f.id === file_id)?.name ?? "");
          onChange({ file_id });
        }}
      />
      <Note>{behind ? tb("about") : t("imageAbout")}</Note>
      {send.isError && <Notice tone="danger">{failure(send.error)}</Notice>}
      <Actions>
        <Button
          small
          kind="light"
          icon="photo"
          label={t("imageUpload")}
          busy={send.isPending}
          onPress={() => send.mutate()}
        />
      </Actions>
      {id && !behind && <Picture key={id} picture={{ file: id, caption: name }} small />}
    </View>
  );
}

const styles = StyleSheet.create({
  field: { gap: 6 },
  link: { flexDirection: "row", alignItems: "center", gap: 6 },
  both: { flex: 1, gap: 6 },
});
