/** Where what a piece of data is worth is typed or chosen, as its kind asks (ADR-0285). */
import { useState } from "react";
import { StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import {
  MOST_PLACES,
  placeOf,
  placesOf,
  slides,
  within,
  type NamedPlace,
  type Worth,
} from "@bragnan/client/values";
import { Field, IconButton, Label, Toggle } from "../kit";
import { Pick, PickDate } from "../Pick";
import { Slide } from "../Slide";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { useWriteValue } from "./data";
import { FindPlace } from "./fields";

export function ValueInput({
  value,
  label,
  onChange,
}: {
  value: Worth;
  label: string;
  onChange: (worth: unknown) => void;
}) {
  const t = useTranslations("shared.pages.data");
  const { kind, value: worth, shape } = value;
  switch (kind) {
    case "number":
      return <NumberField value={value} label={label} onChange={onChange} />;
    case "date":
      return (
        <View style={styles.field}>
          <Label>{label}</Label>
          <PickDate
            label={label}
            clearable
            value={typeof worth === "string" ? worth : ""}
            onChange={(day) => onChange(day || null)}
          />
        </View>
      );
    case "choice":
      return (
        <View style={styles.field}>
          <Label>{label}</Label>
          <Pick
            label={label}
            options={(shape.choices ?? []).map((c) => ({ value: c, label: c }))}
            chosen={typeof worth === "string" ? [worth] : []}
            onChange={([one]) => onChange(one ?? null)}
          />
        </View>
      );
    case "switch":
      return <Switched label={label} on={worth === true} onChange={onChange} />;
    case "place": {
      const place = placeOf(worth);
      return (
        <View style={styles.field}>
          <Label>{label}</Label>
          <FindPlace streets label={label} value={place?.name ?? ""} onPick={onChange} />
        </View>
      );
    }
    case "places":
      return <Places label={label} places={placesOf(worth)} onChange={onChange} add={t("placeAdd")} />;
    default:
      return <Words label={label} text={typeof worth === "string" ? worth : ""} onChange={onChange} />;
  }
}

/** On or off, its name at the other side of the line. */
export function Switched({
  label,
  on,
  onChange,
}: {
  label: string;
  on: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <View style={styles.between}>
      <View style={styles.grow}>
        <Label>{label}</Label>
      </View>
      <Toggle label={label} value={on} onChange={onChange} />
    </View>
  );
}

function NumberField({
  value,
  label,
  onChange,
}: {
  value: Worth;
  label: string;
  onChange: (worth: number | null) => void;
}) {
  const write = useWriteValue();
  // What is being typed stays as it is typed: `1` on the way to `12`, when the least is 5.
  const [typed, setTyped] = useState<string | null>(null);
  const { shape } = value;
  const worth = typeof value.value === "number" ? value.value : null;
  if (slides(shape)) {
    const { min, max, step } = shape;
    return (
      <Slide
        label={label}
        said={write(value) ?? "–"}
        value={worth ?? min ?? 0}
        min={min ?? 0}
        max={max ?? 0}
        step={step ?? 1}
        onChange={onChange}
      />
    );
  }
  return (
    <Field
      label={shape.unit ? `${label} (${shape.unit})` : label}
      accessibilityLabel={label}
      keyboardType="numeric"
      value={typed ?? (worth === null ? "" : String(worth))}
      onBlur={() => setTyped(null)}
      onChangeText={(text) => {
        setTyped(text);
        const n = numberIn(text);
        if (n === null) onChange(null);
        else if (n !== undefined && within(n, shape) === n) onChange(n);
      }}
    />
  );
}

/** A number as it is typed on a phone, with a point or a comma; `null` when nothing is, `undefined` when it is not one. */
export function numberIn(text: string): number | null | undefined {
  const plain = text.replace(/\s/g, "").replace(",", ".");
  if (!plain) return null;
  const n = Number(plain);
  return Number.isFinite(n) ? n : undefined;
}

function Words({
  text,
  label,
  onChange,
}: {
  text: string;
  label: string;
  onChange: (text: string | null) => void;
}) {
  // The server drops the space at the end: not while a word is about to follow it.
  const [typed, setTyped] = useState<string | null>(null);
  return (
    <Field
      label={label}
      multiline
      maxLength={2000}
      value={typed ?? text}
      onBlur={() => setTyped(null)}
      onChangeText={(now) => {
        setTyped(now);
        onChange(now.trim() || null);
      }}
    />
  );
}

/** Places in the order they are visited, each with a day and a word about it. */
export function Places({
  places,
  label,
  add,
  onChange,
}: {
  places: NamedPlace[];
  label: string;
  add: string;
  onChange: (places: NamedPlace[]) => void;
}) {
  const t = useTranslations("shared.pages.data");
  const theme = useTheme();
  const change = (i: number, by: Partial<NamedPlace>) =>
    onChange(places.map((p, n) => (n === i ? { ...p, ...by } : p)));
  const move = (i: number, to: number) => {
    const now = [...places];
    now.splice(to, 0, ...now.splice(i, 1));
    onChange(now);
  };
  return (
    <View style={styles.field}>
      <Label>{label}</Label>
      {places.map((p, i) => (
        <View key={`${p.lat}/${p.lon}/${i}`} style={[styles.place, { borderColor: theme.line }]}>
          <View style={styles.between}>
            <Text numberOfLines={1} style={[styles.grow, styles.name, { color: theme.text }]}>
              {`${i + 1}. ${p.name}`}
            </Text>
            <IconButton
              icon="up"
              label={t("placeUp", { name: p.name })}
              disabled={i === 0}
              onPress={() => move(i, i - 1)}
            />
            <IconButton
              icon="down"
              label={t("placeDown", { name: p.name })}
              disabled={i === places.length - 1}
              onPress={() => move(i, i + 1)}
            />
            <IconButton
              icon="trash"
              label={t("placeRemove", { name: p.name })}
              onPress={() => onChange(places.filter((_, n) => n !== i))}
            />
          </View>
          <PickDate
            label={t("placeDay", { name: p.name })}
            clearable
            value={p.day ?? ""}
            onChange={(day) => change(i, { day: day || undefined })}
          />
          <PlaceNote
            label={t("placeNote", { name: p.name })}
            hint={t("placeNoteHint")}
            note={p.note ?? ""}
            onChange={(note) => change(i, { note: note || undefined })}
          />
        </View>
      ))}
      {places.length < MOST_PLACES && (
        <FindPlace streets label={add} value="" onPick={(place) => onChange([...places, place])} />
      )}
    </View>
  );
}

function PlaceNote({
  label,
  hint,
  note,
  onChange,
}: {
  label: string;
  hint: string;
  note: string;
  onChange: (note: string) => void;
}) {
  const [typed, setTyped] = useState<string | null>(null);
  return (
    <Field
      label={hint}
      accessibilityLabel={label}
      maxLength={300}
      value={typed ?? note}
      onBlur={() => setTyped(null)}
      onChangeText={(now) => {
        setTyped(now);
        onChange(now.trim());
      }}
    />
  );
}

const styles = StyleSheet.create({
  field: { gap: 6 },
  between: { flexDirection: "row", alignItems: "center", gap: 8 },
  grow: { flex: 1 },
  name: { fontSize: 15, lineHeight: 21, fontWeight: "600" },
  place: { borderWidth: 1, borderRadius: 14, padding: 10, gap: 8 },
});
