"use client";

import { ActionIcon, Button, FileButton, Input, TextInput, Tooltip } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { IconMapPin, IconPlus, IconTrash, IconUpload } from "@tabler/icons-react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { isAsking } from "@bragnan/client/asking";
import { PICTURE_TYPES } from "@bragnan/client/pagePicture";
import {
  isSceneFile,
  MOST_LINKS,
  siteAddress,
  WEEK_DAYS,
  whenOf,
  WHENS,
  type TileConfig,
  type TileKind,
  type TileLink,
} from "@bragnan/client/pages";
import {
  fileContentUrl,
  fileKeys,
  uploadFile,
  useFile,
  useFiles,
  useFoundPlaces,
  useMe,
  useWeatherPlaces,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { useTable, useTables } from "@/lib/tables";
import { Explained } from "../Explain";
import { Select } from "../Select";

/** Where the weather is wanted: a place found by its name, never typed as it is. */
export function PlaceField({
  config,
  error,
  label,
  description,
  focused = true,
  streets = false,
  onChange,
}: {
  config: TileConfig;
  error?: string;
  /** What is said of it, when it is not the weather's. */
  label?: string;
  description?: string;
  focused?: boolean;
  /** Addresses and places too, not only cities: for a map. */
  streets?: boolean;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.tile");
  const tc = useTranslations();
  const locale = useLocale();
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 300);
  const found = useWeatherPlaces(q, locale);
  const maps = !!useMe().data?.features?.includes("maps");
  /** What was asked of OpenStreetMap, until something else is typed. */
  const [asked, setAsked] = useState<string | null>(null);
  const more = useFoundPlaces(asked);
  const key = (p: { lat: number; lon: number }) => `${p.lat}/${p.lon}`;
  const now =
    config.place && config.lat !== undefined && config.lon !== undefined
      ? { name: config.place, lat: config.lat, lon: config.lon }
      : null;
  const places = (q.length >= 2 ? (found.data ?? []) : []).filter(
    (p, i, all) => all.findIndex((o) => key(o) === key(p)) === i,
  );
  const addresses = asked && asked === search.trim() ? (more.data ?? []) : [];
  const data = [
    ...addresses.map((p) => ({ value: key(p), label: p.name, hint: p.address || undefined })),
    ...places
      .filter((p) => !addresses.some((a) => key(a) === key(p)))
      .map((p) => ({
        value: key(p),
        label: p.name,
        hint: [p.region, p.country].filter(Boolean).join(", ") || undefined,
      })),
  ];
  if (now && !data.some((d) => d.value === key(now)) && !q)
    data.unshift({ value: key(now), label: now.name, hint: undefined });
  return (
    <Select
      data-autofocus={focused || undefined}
      label={label ?? t("place")}
      description={description ?? t("placeAbout")}
      placeholder={t("placeChoose")}
      nothingFoundMessage={
        (more.isError && asked) || found.isError
          ? errorMessage(more.error ?? found.error, tc)
          : t(q.length < 2 ? "placeType" : "placeNone")
      }
      allowDeselect={false}
      filter={() => true}
      searchValue={search}
      onSearchChange={setSearch}
      // Typed and not asked yet, or asked and not answered: it is looking.
      searching={
        search.trim().length >= 2 &&
        (search.trim() !== q || isAsking(found) || (asked === search.trim() && isAsking(more)))
      }
      value={now && key(now)}
      error={error}
      data={data}
      actions={
        streets && maps && q.length >= 2 && asked !== search.trim()
          ? [
              {
                label: t("placeMore", { text: search.trim() }),
                icon: <IconMapPin size={15} aria-hidden="true" />,
                stays: true,
                run: () => setAsked(search.trim()),
              },
            ]
          : undefined
      }
      onChange={(value) => {
        const p = [...addresses, ...places].find((o) => key(o) === value);
        if (p)
          onChange({
            place: p.name,
            lat: p.lat,
            lon: p.lon,
            ...(config.unit ? { unit: config.unit } : null),
          });
      }}
    />
  );
}

/** The sites of a widget of shortcuts, one line each. */
export function LinkFields({
  links,
  error,
  onChange,
}: {
  links: TileLink[];
  error?: string;
  onChange: (links: TileLink[]) => void;
}) {
  const t = useTranslations("pages.tile");
  const [left, setLeft] = useState<number | null>(null);
  const change = (i: number, by: Partial<TileLink>) =>
    onChange(links.map((l, n) => (n === i ? { ...l, ...by } : l)));
  return (
    <Input.Wrapper label={t("links")} description={t("linksAbout")} error={error} labelElement="div">
      <ul className="m-0 mt-2 flex list-none flex-col gap-2 p-0">
        {links.map((l, i) => (
          <li key={i} className="flex items-start gap-2">
            <TextInput
              className="min-w-0 flex-[3]"
              type="url"
              inputMode="url"
              data-autofocus={i === 0 || undefined}
              aria-label={t("linkUrl", { n: i + 1 })}
              placeholder="example.com"
              maxLength={2000}
              value={l.url}
              error={left === i && l.url.trim() && !siteAddress(l.url) ? t("linkWrong") : undefined}
              onBlur={() => setLeft(i)}
              onFocus={() => setLeft(null)}
              onChange={(e) => change(i, { url: e.currentTarget.value })}
            />
            <TextInput
              className="min-w-0 flex-[2]"
              aria-label={t("linkName", { n: i + 1 })}
              placeholder={t("linkNameHint")}
              maxLength={80}
              value={l.name}
              onChange={(e) => change(i, { name: e.currentTarget.value })}
            />
            <Tooltip label={t("linkRemove", { n: i + 1 })}>
              <ActionIcon
                variant="subtle"
                color="gray"
                size={36}
                aria-label={t("linkRemove", { n: i + 1 })}
                onClick={() =>
                  onChange(links.length === 1 ? [{ name: "", url: "" }] : links.filter((_, n) => n !== i))
                }
              >
                <IconTrash size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </li>
        ))}
      </ul>
      {links.length < MOST_LINKS && (
        <Button
          className="mt-2"
          size="compact-sm"
          variant="subtle"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() => onChange([...links, { name: "", url: "" }])}
        >
          {t("linkAdd")}
        </Button>
      )}
    </Input.Wrapper>
  );
}

/** One of the files, or one brought now. */
export function FileField({
  id,
  label,
  description,
  placeholder,
  nothing,
  upload,
  uploadInfo,
  accept,
  fits,
  focused = false,
  error,
  onChange,
}: {
  id?: string;
  label: string;
  description: string;
  placeholder: string;
  /** When no file matches what is searched. */
  nothing: string;
  /** The button that brings one, and what it does. */
  upload: string;
  uploadInfo: string;
  /** Of the window that chooses a file on the computer. */
  accept: string;
  fits: (mime: string, name: string) => boolean;
  focused?: boolean;
  error?: string;
  onChange: (file: string | null) => void;
}) {
  const tc = useTranslations();
  const qc = useQueryClient();
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 200);
  const found = useFiles(q ? { q } : { recent: true });
  const chosen = useFile(id ?? null).data;
  const send = useMutation({
    mutationFn: (file: File) => uploadFile(file, { name: file.name }),
    onSuccess: (file) => {
      void qc.invalidateQueries({ queryKey: fileKeys.all });
      onChange(file.id);
    },
  });
  const fitting = (found.data?.files ?? []).filter((f) => fits(f.mime, f.name));
  const all = chosen && !fitting.some((f) => f.id === chosen.id) ? [chosen, ...fitting] : fitting;
  return (
    <div className="flex flex-col gap-2">
      <Select
        data-autofocus={focused || undefined}
        label={label}
        description={description}
        placeholder={placeholder}
        nothingFoundMessage={nothing}
        allowDeselect={false}
        filter={() => true}
        searchValue={search}
        onSearchChange={setSearch}
        searching={search.trim() !== q || isAsking(found)}
        value={id ?? null}
        error={error ?? (send.isError ? errorMessage(send.error, tc) : undefined)}
        data={all.map((f) => ({ value: f.id, label: f.name }))}
        onChange={onChange}
      />
      <FileButton accept={accept} onChange={(file) => file && send.mutate(file)}>
        {(props) => (
          <Explained info={uploadInfo}>
            <Button
              {...props}
              className="self-start"
              size="compact-sm"
              variant="light"
              loading={send.isPending}
              leftSection={<IconUpload size={14} aria-hidden="true" />}
            >
              {upload}
            </Button>
          </Explained>
        )}
      </FileButton>
    </div>
  );
}

/** What a 3D object of a page is made from. */
export function SceneField({
  id,
  error,
  onChange,
}: {
  id?: string;
  error?: string;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.tile");
  const tips = useTranslations("tips.pages");
  return (
    <FileField
      focused
      id={id}
      label={t("scene")}
      description={t("sceneAbout")}
      placeholder={t("sceneChoose")}
      nothing={t("sceneNone")}
      upload={t("sceneUpload")}
      uploadInfo={tips("uploadScene")}
      accept=".glb,.stl,.json"
      fits={isSceneFile}
      error={error}
      onChange={(file_id) => onChange(file_id ? { file_id } : {})}
    />
  );
}

/** A picture of the files, or one brought now. `behind`: for the back of a page, which shows it in small itself. */
export function ImageField({
  id,
  behind,
  error,
  onChange,
}: {
  id?: string;
  behind?: boolean;
  error?: string;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.tile");
  const tb = useTranslations("pages.behind");
  const tips = useTranslations("tips.pages");
  const chosen = useFile(id ?? null).data;
  return (
    <div className="flex flex-col gap-2">
      <FileField
        focused={!behind}
        id={id}
        label={behind ? tb("own") : t("image")}
        description={behind ? tb("about") : t("imageAbout")}
        placeholder={t("imageChoose")}
        nothing={t("imageNone")}
        upload={t("imageUpload")}
        uploadInfo={tips("upload")}
        accept={behind ? PICTURE_TYPES.join(",") : "image/*"}
        fits={(mime) => (behind ? PICTURE_TYPES.includes(mime) : mime.startsWith("image/"))}
        error={error}
        onChange={(file_id) => onChange(file_id ? { file_id } : {})}
      />
      {id && !behind && (
        // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
        <img
          src={fileContentUrl(id)}
          alt={chosen?.name ?? ""}
          className="max-h-[200px] w-full rounded-xl border border-line object-contain"
        />
      )}
    </div>
  );
}

/** The table a widget shows, and one of its views. `label` when it is only a part of the widget: then it may have none. */
export function TableFields({
  label,
  about,
  config,
  errors,
  onChange,
}: {
  label?: string;
  about?: string;
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.tile");
  const go = useUi((s) => s.go);
  const tables = useTables();
  const views = useTable(config.table_id).data?.views ?? [];
  return (
    <>
      <Select
        data-autofocus={label ? undefined : true}
        label={label ?? t("table")}
        description={about}
        placeholder={t("tableChoose")}
        nothingFoundMessage={t("noTable")}
        allowDeselect={!!label}
        clearable={!!label}
        value={config.table_id ?? null}
        error={errors.table_id}
        data={(tables.data ?? []).map((x) => ({
          value: x.id,
          label: x.name,
          hint: x.description ?? undefined,
        }))}
        actions={[{ label: t("newTable"), run: () => go({ panel: "tables" }) }]}
        onChange={(table_id) => onChange(table_id ? { table_id } : {})}
      />
      {views.length > 0 && (
        <Select
          label={t("view")}
          clearable
          placeholder={t("viewAll")}
          value={config.view_id ?? null}
          error={errors.view_id}
          data={views.map((v) => ({ value: v.id, label: v.name }))}
          onChange={(view_id) =>
            onChange({
              table_id: config.table_id,
              ...(view_id && { view_id }),
              ...(config.where && { where: config.where }),
            })
          }
        />
      )}
    </>
  );
}

/** The days that tasks or the calendar keep to. */
export function WhenField({
  kind,
  config,
  onChange,
}: {
  kind: TileKind;
  config: TileConfig;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages");
  const { when: _, ...rest } = config;
  // The calendar shows a week by itself.
  const usual = kind === "agenda" ? "week" : "all";
  const choices = kind === "agenda" ? WHENS : (["all", ...WHENS] as const);
  return (
    <Select
      label={t("tile.when")}
      description={t(kind === "tasks" ? "tile.whenTasks" : "tile.whenAgenda")}
      allowDeselect={false}
      value={whenOf(config) ?? usual}
      data={choices.map((w) => ({ value: w, label: t(`when.${w}`, { days: WEEK_DAYS }) }))}
      onChange={(when) => onChange(when && when !== usual ? { ...rest, when } : rest)}
    />
  );
}
