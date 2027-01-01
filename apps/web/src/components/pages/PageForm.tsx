"use client";

import { TextInput, UnstyledButton } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { pictureChange, pictureOf } from "@bragnan/client/pagePicture";
import { startIcon, STARTS, startTiles, type Start } from "@bragnan/client/pages";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useCreatePage, useRemovePicture, useSetPicture, useUpdatePage, type Page } from "@/lib/pages";
import { useUi } from "@/lib/store";
import { SYMBOLS } from "@/lib/workspaces";
import { Alert } from "../Alert";
import { SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Tile as Choice } from "../panels/AvatarSettings";
import { AskForPage } from "./AskForPage";
import { ColourChoice } from "./ColourChoice";
import { PageMark } from "./meta";
import { Miniature } from "./Miniature";
import { PictureFields } from "./PictureFields";

/** A new page: what it begins with, then how it looks. */
export function PageForm({ start, onClose }: { start?: Start; onClose: () => void }) {
  const t = useTranslations("pages");
  return (
    <FormModal opened onClose={onClose} title={t("new")} size="lg">
      <PageLooks start={start} onClose={onClose} />
    </FormModal>
  );
}

/** The name, the symbol, the colour and the picture of a page; for a new one, what it begins with too. */
export function PageLooks({ page, start, onClose }: { page?: Page; start?: Start; onClose: () => void }) {
  const t = useTranslations("pages");
  const ts = useTranslations("workspaces.symbols");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const create = useCreatePage();
  const update = useUpdatePage();
  const [begins, setBegins] = useState<Start>(start ?? "day");
  // The name of what it begins with, until another one is written.
  const [typed, setTyped] = useState<string | null>(page?.name ?? null);
  const name = typed ?? (begins === "blank" ? "" : t(`starts.${begins}.name`));
  // Its symbol too.
  const [picked, setIcon] = useState<string | null | undefined>(page ? page.icon : undefined);
  const icon = picked === undefined ? startIcon(begins) : picked;
  const [colour, setColour] = useState<string | null>(page?.colour ?? null);
  const [behind, setBehind] = useState(() => pictureOf(page));
  const put = useSetPicture();
  const take = useRemovePicture();
  /** The page once it is made: what is wrong with its picture does not make a second one. */
  const [made, setMade] = useState<Page | null>(null);
  const saving = [page || made ? update : create, put, take];
  const failed = saving.find((s) => s.isError)?.error;
  const errors = fieldErrors(failed, tc);
  const save = async () => {
    const looks = { name: name.trim(), icon: icon ?? "", colour: colour ?? "" };
    const known = page ?? made;
    try {
      const now = known
        ? await update.mutateAsync({ id: known.id, ...looks })
        : await create.mutateAsync({ ...looks, start: begins });
      if (!page) setMade(now);
      const change = pictureChange(now, behind);
      if (change) await put.mutateAsync({ id: now.id, ...change });
      else if (change === null) await take.mutateAsync(now.id);
      onClose();
      if (!page) go({ panel: null, pages: now.id });
    } catch {
      // Said under the fields.
    }
  };
  const fields = (
    <form
      className="flex flex-col gap-5"
      aria-label={page ? t("settings.tabs.looks") : t("new")}
      onSubmit={(e) => {
        e.preventDefault();
        for (const s of saving) s.reset();
        void save();
      }}
    >
      {!page && !made && (
        <fieldset className="m-0 border-0 p-0">
          <legend className="mb-2 p-0 text-sm font-medium">{t("starts.title")}</legend>
          <div className="grid grid-cols-3 gap-2 max-sm:grid-cols-1">
            {STARTS.map((s) => (
              <UnstyledButton
                key={s}
                aria-pressed={s === begins}
                className={`flex flex-col gap-2 rounded-xl border p-2 text-sm max-sm:flex-row max-sm:items-center ${
                  s === begins ? "border-accent bg-surface" : "border-line hover:bg-surface"
                }`}
                onClick={() => setBegins(s)}
              >
                <span className="block w-full overflow-hidden rounded-lg max-sm:w-[110px] max-sm:shrink-0">
                  <Miniature tiles={startTiles(s)} />
                </span>
                <span className="block px-1 pb-1">
                  <span className="block font-medium">{t(`starts.${s}.name`)}</span>
                  <span className="block text-xs text-muted">{t(`starts.${s}.about`)}</span>
                </span>
              </UnstyledButton>
            ))}
          </div>
        </fieldset>
      )}
      <TextInput
        data-autofocus
        label={t("form.name")}
        required
        maxLength={80}
        value={name}
        error={errors.name}
        onChange={(e) => setTyped(e.currentTarget.value)}
      />
      <fieldset className="m-0 border-0 p-0">
        <legend className="mb-2 p-0 text-sm font-medium">{t("form.icon")}</legend>
        <div
          role="radiogroup"
          aria-label={t("form.icon")}
          className="grid grid-cols-[repeat(auto-fill,minmax(42px,1fr))] gap-1.5"
        >
          {[null, ...Object.keys(SYMBOLS)].map((s) => (
            <Choice
              key={s ?? "page"}
              choice={s}
              selected={icon}
              onSelect={setIcon}
              label={s ? ts(s) : t("form.iconUsual")}
            >
              <PageMark page={{ icon: s, colour }} size={32} />
            </Choice>
          ))}
        </div>
      </fieldset>
      <ColourChoice label={t("form.colour")} colour={colour} onChange={setColour} />
      <PictureFields
        page={page}
        tiles={page ? page.tiles : startTiles(begins)}
        choice={behind}
        error={errors.picture ?? errors.file_id}
        onChange={setBehind}
      />
      {failed && !errors.name && !errors.picture && !errors.file_id && (
        <Alert color="red">{errorMessage(failed, tc)}</Alert>
      )}
      <FormActions onCancel={onClose}>
        <SubmitButton disabled={!name.trim()} loading={saving.some((s) => s.isPending)}>
          {page ? tc("common.save") : t("form.make")}
        </SubmitButton>
      </FormActions>
    </form>
  );
  // Once it is made, only what is wrong with its picture is left to change.
  if (page || made) return fields;
  return (
    <div className="flex flex-col gap-6">
      <AskForPage />
      {fields}
    </div>
  );
}
