"use client";

import { Button, Input, SegmentedControl, Switch } from "@mantine/core";
import { IconPhotoOff } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { ComponentProps } from "react";
import { FITS, READY, VEILS, type PictureChoice } from "@bragnan/client/pagePicture";
import { fileContentUrl } from "@/lib/api";
import type { Page } from "@/lib/pages";
import { Notice } from "../Notice";
import { behindUrl, readyUrl } from "./Behind";
import { ImageField } from "./fields";
import { Miniature } from "./Miniature";

/** The picture behind a page (ADR-0266), with the page as it will be. */
export function PictureFields({
  page,
  tiles,
  choice,
  error,
  onChange,
}: {
  page?: Page;
  tiles: ComponentProps<typeof Miniature>["tiles"];
  choice: PictureChoice;
  error?: string;
  onChange: (choice: PictureChoice) => void;
}) {
  const t = useTranslations("pages.behind");
  const src = choice.file
    ? fileContentUrl(choice.file)
    : choice.ready
      ? readyUrl(choice.ready)
      : choice.kept && page
        ? behindUrl(page)
        : null;
  return (
    <fieldset className="m-0 flex flex-col gap-3 border-0 p-0">
      <legend className="mb-1 p-0 text-sm font-medium">{t("title")}</legend>
      {page?.picture?.gone && !choice.file && <Notice tone="warn">{t("gone")}</Notice>}
      <Input.Wrapper label={t("ready")} description={t("readyAbout")} labelElement="div">
        <div role="radiogroup" aria-label={t("ready")} className="page-photos">
          {READY.map((id) => (
            <label key={id}>
              <input
                type="radio"
                name="page-photo"
                className="sr-only"
                checked={!choice.file && choice.ready === id}
                onChange={() => onChange({ ...choice, file: null, ready: id })}
                // Pressed again, the one that is chosen is taken off: a radio says nothing of it by itself.
                onClick={() =>
                  !choice.file && choice.ready === id && onChange({ ...choice, ready: null, kept: false })
                }
              />
              {/* eslint-disable-next-line @next/next/no-img-element -- small already */}
              <img src={readyUrl(id, true)} alt="" loading="lazy" />
              <span>{t(`photos.${id}`)}</span>
            </label>
          ))}
        </div>
      </Input.Wrapper>
      <ImageField
        id={choice.file ?? undefined}
        behind
        error={error}
        onChange={({ file_id }) => file_id && onChange({ ...choice, file: file_id, ready: null })}
      />
      {src && (
        <>
          <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)] gap-4 max-sm:grid-cols-1">
            <div className="overflow-hidden rounded-xl border border-line">
              <Miniature tiles={tiles} behind={{ src, looks: choice }} />
            </div>
            <div className="flex flex-col gap-3">
              <Input.Wrapper label={t("fit")} labelElement="div">
                <SegmentedControl
                  fullWidth
                  size="xs"
                  aria-label={t("fit")}
                  value={choice.fit}
                  data={FITS.map((value) => ({ value, label: t(`fits.${value}`) }))}
                  onChange={(fit) => onChange({ ...choice, fit })}
                />
              </Input.Wrapper>
              <Input.Wrapper label={t("veil")} description={t("veilAbout")} labelElement="div">
                <SegmentedControl
                  fullWidth
                  size="xs"
                  mt={6}
                  aria-label={t("veil")}
                  value={choice.veil}
                  data={VEILS.map((value) => ({ value, label: t(`veils.${value}`) }))}
                  onChange={(veil) => onChange({ ...choice, veil })}
                />
              </Input.Wrapper>
              <Switch
                label={t("blurred")}
                checked={choice.blurred}
                onChange={(e) => onChange({ ...choice, blurred: e.currentTarget.checked })}
              />
            </div>
          </div>
          <Button
            className="self-start"
            size="compact-sm"
            variant="subtle"
            color="gray"
            leftSection={<IconPhotoOff size={14} aria-hidden="true" />}
            onClick={() => onChange({ ...choice, file: null, ready: null, kept: false })}
          >
            {t("off")}
          </Button>
        </>
      )}
    </fieldset>
  );
}
