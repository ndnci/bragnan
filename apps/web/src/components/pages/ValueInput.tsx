"use client";

import { ActionIcon, Input, NumberInput, Slider, Switch, Textarea, TextInput, Tooltip } from "@mantine/core";
import { IconChevronDown, IconChevronUp, IconTrash } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { around } from "@bragnan/client/measure";
import {
  MOST_PLACES,
  placeOf,
  placesOf,
  slides,
  within,
  type NamedPlace,
  type Worth,
} from "@bragnan/client/values";
import { DateField } from "../DateField";
import { Select } from "../Select";
import { useWriteValue } from "./data";
import { PlaceField } from "./fields";

/** Where what a value is worth is typed or chosen, as its kind asks. */
export function ValueInput({
  value,
  label,
  error,
  onChange,
}: {
  value: Worth;
  label: string;
  error?: string;
  onChange: (worth: unknown) => void;
}) {
  const { kind, value: worth, shape } = value;
  switch (kind) {
    case "number":
      return <NumberField value={value} label={label} error={error} onChange={onChange} />;
    case "date":
      return (
        <DateField
          label={label}
          error={error}
          clearable
          value={typeof worth === "string" ? worth : ""}
          onChange={(day) => onChange(day || null)}
        />
      );
    case "choice":
      return (
        <Select
          label={label}
          error={error}
          clearable
          value={typeof worth === "string" ? worth : null}
          data={(shape.choices ?? []).map((c) => ({ value: c, label: c }))}
          onChange={(c) => onChange(c)}
        />
      );
    case "switch":
      return (
        <Switch
          label={label}
          error={error}
          checked={worth === true}
          onChange={(e) => onChange(e.currentTarget.checked)}
        />
      );
    case "place":
      return (
        <PlaceOne label={label} error={error} place={placeOf(worth)} onChange={(place) => onChange(place)} />
      );
    case "places":
      return <Places label={label} error={error} places={placesOf(worth)} onChange={onChange} />;
    default:
      return (
        <Words
          label={label}
          error={error}
          text={typeof worth === "string" ? worth : ""}
          onChange={onChange}
        />
      );
  }
}

function NumberField({
  value,
  label,
  error,
  onChange,
}: {
  value: Worth;
  label: string;
  error?: string;
  onChange: (worth: number | null) => void;
}) {
  const write = useWriteValue();
  const locale = useLocale();
  // What is being typed stays as it is typed: `1` on the way to `12`, when the least is 5.
  const [typed, setTyped] = useState<number | string | null>(null);
  const { shape } = value;
  const worth = typeof value.value === "number" ? value.value : null;
  if (slides(shape))
    return (
      <Input.Wrapper error={error} labelElement="div">
        <div className="mb-1 flex items-baseline justify-between gap-3 text-sm">
          <Input.Label labelElement="div" dir="auto">
            {label}
          </Input.Label>
          <span className="font-medium tabular-nums">{write(value) ?? "–"}</span>
        </div>
        <Slider
          thumbLabel={label}
          min={shape.min ?? undefined}
          max={shape.max ?? undefined}
          step={shape.step ?? 1}
          label={null}
          value={worth ?? shape.min ?? 0}
          onChange={onChange}
        />
      </Input.Wrapper>
    );
  return (
    <NumberInput
      label={label}
      error={error}
      min={shape.min ?? undefined}
      max={shape.max ?? undefined}
      step={shape.step ?? 1}
      {...(shape.unit && around(shape.unit, locale))}
      value={typed ?? worth ?? ""}
      onBlur={() => setTyped(null)}
      onChange={(n) => {
        setTyped(n);
        if (n === "") onChange(null);
        else if (typeof n === "number" && within(n, shape) === n) onChange(n);
      }}
    />
  );
}

function Words({
  text,
  label,
  error,
  onChange,
}: {
  text: string;
  label: string;
  error?: string;
  onChange: (text: string | null) => void;
}) {
  // The server drops the space at the end: not while a word is about to follow it.
  const [typed, setTyped] = useState<string | null>(null);
  return (
    <Textarea
      label={label}
      error={error}
      autosize
      minRows={1}
      maxRows={6}
      maxLength={2000}
      value={typed ?? text}
      onBlur={() => setTyped(null)}
      onChange={(e) => {
        setTyped(e.currentTarget.value);
        onChange(e.currentTarget.value.trim() || null);
      }}
    />
  );
}

function PlaceOne({
  place,
  label,
  error,
  onChange,
}: {
  place: NamedPlace | null;
  label: string;
  error?: string;
  onChange: (place: NamedPlace) => void;
}) {
  return (
    <PlaceField
      focused={false}
      streets
      label={label}
      description=""
      error={error}
      config={place ? { place: place.name, lat: place.lat, lon: place.lon } : {}}
      onChange={({ place: name = "", lat = 0, lon = 0 }) => onChange({ name, lat, lon })}
    />
  );
}

/** Places in the order they are visited, each with a day and a word about it. */
export function Places({
  places,
  label,
  error,
  onChange,
}: {
  places: NamedPlace[];
  label: string;
  error?: string;
  onChange: (places: NamedPlace[]) => void;
}) {
  const t = useTranslations("pages.data");
  const change = (i: number, by: Partial<NamedPlace>) =>
    onChange(places.map((p, n) => (n === i ? { ...p, ...by } : p)));
  const move = (i: number, to: number) => {
    const now = [...places];
    now.splice(to, 0, ...now.splice(i, 1));
    onChange(now);
  };
  return (
    <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
      <legend className="mb-1.5 p-0 text-sm font-medium" dir="auto">
        {label}
      </legend>
      {places.length > 0 && (
        <ol className="m-0 flex list-none flex-col gap-2 p-0">
          {places.map((p, i) => (
            <li key={`${p.lat}/${p.lon}/${i}`} className="rounded-xl border border-line p-2.5">
              <div className="flex items-center gap-1">
                <span className="min-w-0 flex-1 truncate text-sm font-medium" dir="auto">
                  {i + 1}. {p.name}
                </span>
                <Act label={t("placeUp", { name: p.name })} onClick={i > 0 ? () => move(i, i - 1) : null}>
                  <IconChevronUp size={16} aria-hidden="true" />
                </Act>
                <Act
                  label={t("placeDown", { name: p.name })}
                  onClick={i < places.length - 1 ? () => move(i, i + 1) : null}
                >
                  <IconChevronDown size={16} aria-hidden="true" />
                </Act>
                <Act
                  label={t("placeRemove", { name: p.name })}
                  onClick={() => onChange(places.filter((_, n) => n !== i))}
                >
                  <IconTrash size={15} aria-hidden="true" />
                </Act>
              </div>
              <div className="mt-1.5 flex flex-wrap gap-2">
                <DateField
                  className="min-w-0 flex-[1_1_130px]"
                  size="xs"
                  aria-label={t("placeDay", { name: p.name })}
                  placeholder={t("placeDayHint")}
                  clearable
                  value={p.day ?? ""}
                  onChange={(day) => change(i, { day: day || undefined })}
                />
                <Note
                  label={t("placeNote", { name: p.name })}
                  hint={t("placeNoteHint")}
                  note={p.note ?? ""}
                  onChange={(note) => change(i, { note: note || undefined })}
                />
              </div>
            </li>
          ))}
        </ol>
      )}
      {places.length < MOST_PLACES && (
        <PlaceField
          // Empty again once the place is in the list.
          key={places.length}
          focused={false}
          streets
          label={t("placeAdd")}
          description=""
          error={error}
          config={{}}
          onChange={({ place: name = "", lat = 0, lon = 0 }) => onChange([...places, { name, lat, lon }])}
        />
      )}
    </fieldset>
  );
}

function Note({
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
    <TextInput
      className="min-w-0 flex-[2_1_160px]"
      size="xs"
      aria-label={label}
      placeholder={hint}
      maxLength={300}
      value={typed ?? note}
      onBlur={() => setTyped(null)}
      onChange={(e) => {
        setTyped(e.currentTarget.value);
        onChange(e.currentTarget.value.trim());
      }}
    />
  );
}

function Act({
  label,
  onClick,
  children,
}: {
  label: string;
  onClick: (() => void) | null;
  children: React.ReactNode;
}) {
  return (
    <Tooltip label={label} disabled={!onClick}>
      <ActionIcon
        variant="subtle"
        color="gray"
        size={26}
        aria-label={label}
        disabled={!onClick}
        data-reason-shown
        onClick={onClick ?? undefined}
      >
        {children}
      </ActionIcon>
    </Tooltip>
  );
}
