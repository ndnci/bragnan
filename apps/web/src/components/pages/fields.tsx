"use client";

import { ActionIcon, Button, FileButton, Input, TextInput, Tooltip } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { IconPlus, IconTrash, IconUpload } from "@tabler/icons-react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { PICTURE_TYPES } from "@bragnan/client/pagePicture";
import { MOST_LINKS, siteAddress, type TileConfig, type TileLink } from "@bragnan/client/pages";
import { fileContentUrl, fileKeys, uploadFile, useFile, useFiles, useWeatherPlaces } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { Explained } from "../Explain";
import { Select } from "../Select";

/** Where the weather is wanted: a place found by its name, never typed as it is. */
export function PlaceField({
  config,
  error,
  label,
  description,
  focused = true,
  onChange,
}: {
  config: TileConfig;
  error?: string;
  /** What is said of it, when it is not the weather's. */
  label?: string;
  description?: string;
  focused?: boolean;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.tile");
  const tc = useTranslations();
  const locale = useLocale();
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 300);
  const found = useWeatherPlaces(q, locale);
  const key = (p: { lat: number; lon: number }) => `${p.lat}/${p.lon}`;
  const now =
    config.place && config.lat !== undefined && config.lon !== undefined
      ? { name: config.place, lat: config.lat, lon: config.lon }
      : null;
  const places = (q.length >= 2 ? (found.data ?? []) : []).filter(
    (p, i, all) => all.findIndex((o) => key(o) === key(p)) === i,
  );
  const data = places.map((p) => ({
    value: key(p),
    label: p.name,
    hint: [p.region, p.country].filter(Boolean).join(", ") || undefined,
  }));
  if (now && !data.some((d) => d.value === key(now)) && !q)
    data.unshift({ value: key(now), label: now.name, hint: undefined });
  return (
    <Select
      data-autofocus={focused || undefined}
      label={label ?? t("place")}
      description={description ?? t("placeAbout")}
      placeholder={t("placeChoose")}
      nothingFoundMessage={
        found.isError ? errorMessage(found.error, tc) : t(q.length < 2 ? "placeType" : "placeNone")
      }
      allowDeselect={false}
      filter={() => true}
      searchValue={search}
      onSearchChange={setSearch}
      value={now && key(now)}
      error={error}
      data={data}
      onChange={(value) => {
        const p = places.find((o) => key(o) === value);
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
      onChange({ file_id: file.id });
    },
  });
  const pictures = (found.data?.files ?? []).filter((f) =>
    behind ? PICTURE_TYPES.includes(f.mime) : f.mime.startsWith("image/"),
  );
  const all = chosen && !pictures.some((f) => f.id === chosen.id) ? [chosen, ...pictures] : pictures;
  return (
    <div className="flex flex-col gap-2">
      <Select
        data-autofocus={behind ? undefined : true}
        label={behind ? tb("own") : t("image")}
        description={behind ? tb("about") : t("imageAbout")}
        placeholder={t("imageChoose")}
        nothingFoundMessage={t("imageNone")}
        allowDeselect={false}
        filter={() => true}
        searchValue={search}
        onSearchChange={setSearch}
        value={id ?? null}
        error={error ?? (send.isError ? errorMessage(send.error, tc) : undefined)}
        data={all.map((f) => ({ value: f.id, label: f.name }))}
        onChange={(file_id) => onChange(file_id ? { file_id } : {})}
      />
      <FileButton
        accept={behind ? PICTURE_TYPES.join(",") : "image/*"}
        onChange={(file) => file && send.mutate(file)}
      >
        {(props) => (
          <Explained info={tips("upload")}>
            <Button
              {...props}
              className="self-start"
              size="compact-sm"
              variant="light"
              loading={send.isPending}
              leftSection={<IconUpload size={14} aria-hidden="true" />}
            >
              {t("imageUpload")}
            </Button>
          </Explained>
        )}
      </FileButton>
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
