"use client";

import { Button, Stepper, TextInput, UnstyledButton } from "@mantine/core";
import { IconArrowLeft, IconPhoto, IconSparkles } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState, type FormEvent, type ReactNode } from "react";
import { pictureChange, pictureOf } from "@bragnan/client/pagePicture";
import { startIcon, startsFor, startTiles, type Start } from "@bragnan/client/pages";
import { useCan } from "@/lib/access";
import { useMe } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useCreatePage, useRemovePicture, useSetPicture, useUpdatePage, type Page } from "@/lib/pages";
import { useUi } from "@/lib/store";
import { SYMBOLS } from "@/lib/workspaces";
import { Alert } from "../Alert";
import { DisabledReason, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Tile as Choice } from "../panels/AvatarSettings";
import { AskForPage } from "./AskForPage";
import { ColourChoice } from "./ColourChoice";
import { PageMark } from "./meta";
import { Miniature } from "./Miniature";
import { PictureFields } from "./PictureFields";

/** What a new page begins with: something ready, or what one asks of Bragnan. */
type Begins = Start | "ask";

/** A new page, one thing at a time: what it begins with, its name and its look, then a picture for who wants one. */
export function PageForm({ start, onClose }: { start?: Start; onClose: () => void }) {
  const t = useTranslations("pages");
  const tips = useTranslations("tips.pages");
  const tc = useTranslations("common");
  const me = useMe().data;
  const [begins, setBegins] = useState<Begins | null>(start ?? null);
  const [at, setAt] = useState(start ? 1 : 0);
  const from = begins === "ask" ? null : begins;
  const looks = useLooks({ start: from, onClose, onName: () => setAt(1) });
  const back = (
    <Button
      variant="subtle"
      color="gray"
      className="me-auto"
      leftSection={<IconArrowLeft size={16} aria-hidden="true" />}
      onClick={() => setAt(at - 1)}
    >
      {tc("back")}
    </Button>
  );
  const make = (
    <SubmitButton disabled={!looks.ready} loading={looks.saving}>
      {t("form.make")}
    </SubmitButton>
  );
  return (
    <FormModal opened onClose={onClose} title={t("new")} size="xl">
      <Stepper
        active={at}
        // Once it is made, what it began with is decided.
        onStepClick={(to) => (to > 0 || !looks.made) && setAt(to)}
        allowNextStepsSelect={false}
        size="sm"
        iconSize={30}
        aria-label={t("steps.label")}
        className="page-steps"
      >
        <Stepper.Step label={t("steps.begin")}>
          <Beginnings
            chosen={begins}
            me={me}
            onChoose={(to) => {
              setBegins(to);
              setAt(1);
            }}
          />
        </Stepper.Step>
        <Stepper.Step label={t(begins === "ask" ? "steps.wish" : "steps.looks")}>
          {begins === "ask" ? (
            <div className="flex flex-col gap-5">
              <AskForPage />
              <div className="flex">{back}</div>
            </div>
          ) : (
            <form className="flex flex-col gap-5" aria-label={t("new")} onSubmit={looks.submit}>
              {looks.fields}
              {looks.failure}
              <div className="flex flex-wrap items-center justify-end gap-2">
                {!looks.made && back}
                <DisabledReason reason={looks.ready ? null : tc("fillRequired")} info={tips("pictureNext")}>
                  <Button
                    variant="default"
                    disabled={!looks.ready}
                    leftSection={<IconPhoto size={16} aria-hidden="true" />}
                    onClick={() => setAt(2)}
                  >
                    {t("steps.addPicture")}
                  </Button>
                </DisabledReason>
                {make}
              </div>
            </form>
          )}
        </Stepper.Step>
        {begins !== "ask" && (
          <Stepper.Step label={t("steps.picture")} description={t("steps.optional")}>
            <form className="flex flex-col gap-5" aria-label={t("new")} onSubmit={looks.submit}>
              {looks.picture(from ? startTiles(from, me) : [])}
              {looks.failure}
              <div className="flex flex-wrap items-center justify-end gap-2">
                {back}
                {make}
              </div>
            </form>
          </Stepper.Step>
        )}
      </Stepper>
    </FormModal>
  );
}

/** Each thing a page can begin with, in a picture. One press goes on. */
function Beginnings({
  chosen,
  me,
  onChoose,
}: {
  chosen: Begins | null;
  me: Parameters<typeof startsFor>[0];
  onChoose: (to: Begins) => void;
}) {
  const t = useTranslations("pages.starts");
  const asks = useCan("ask");
  const frame = (s: Begins) =>
    `rounded-xl border text-sm ${s === chosen ? "border-accent bg-surface" : "border-line hover:bg-surface"}`;
  return (
    <section aria-label={t("title")} className="flex flex-col gap-3">
      <p className="m-0 text-sm text-muted">{t("about")}</p>
      {asks && (
        <UnstyledButton
          aria-pressed={chosen === "ask"}
          className={`flex items-center gap-3 p-3.5 ${frame("ask")}`}
          onClick={() => onChoose("ask")}
        >
          <span className="grid size-10 shrink-0 place-items-center rounded-lg bg-accent/15 text-accent">
            <IconSparkles size={20} aria-hidden="true" />
          </span>
          <span>
            <span className="block font-medium">{t("ask.name")}</span>
            <span className="block text-xs text-muted">{t("ask.about")}</span>
          </span>
        </UnstyledButton>
      )}
      <div className="grid grid-cols-3 gap-2.5 max-sm:grid-cols-1">
        {startsFor(me).map((s) => (
          <UnstyledButton
            key={s}
            aria-pressed={s === chosen}
            className={`flex flex-col gap-2 p-2 max-sm:flex-row max-sm:items-center ${frame(s)}`}
            onClick={() => onChoose(s)}
          >
            <span className="block w-full overflow-hidden rounded-lg max-sm:w-[110px] max-sm:shrink-0">
              <Miniature tiles={startTiles(s, me)} />
            </span>
            <span className="block px-1 pb-1">
              <span className="block font-medium">{t(`${s}.name`)}</span>
              <span className="block text-xs text-muted">{t(`${s}.about`)}</span>
            </span>
          </UnstyledButton>
        ))}
      </div>
    </section>
  );
}

/** The name, the symbol, the colour and the picture of a page that is there. */
export function PageLooks({ page, onClose }: { page: Page; onClose: () => void }) {
  const t = useTranslations("pages");
  const tc = useTranslations("common");
  const looks = useLooks({ page, onClose });
  return (
    <form className="flex flex-col gap-5" aria-label={t("settings.tabs.looks")} onSubmit={looks.submit}>
      {looks.fields}
      {looks.picture(page.tiles)}
      {looks.failure}
      <FormActions onCancel={onClose}>
        <SubmitButton disabled={!looks.ready} loading={looks.saving}>
          {tc("save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** What a page looks like, and how it is kept: the page that is there, or a new one that begins with `start`. */
function useLooks({
  page,
  start,
  onClose,
  onName,
}: {
  page?: Page;
  start?: Start | null;
  onClose: () => void;
  /** The server refuses the name: where it is written has to be in sight. */
  onName?: () => void;
}) {
  const t = useTranslations("pages");
  const ts = useTranslations("workspaces.symbols");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const create = useCreatePage();
  const update = useUpdatePage();
  const begins = start ?? "blank";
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
    } catch (e) {
      // Said under the fields.
      if (fieldErrors(e, tc).name) onName?.();
    }
  };
  return {
    made,
    ready: !!name.trim(),
    saving: saving.some((s) => s.isPending),
    submit: (e: FormEvent) => {
      e.preventDefault();
      for (const s of saving) s.reset();
      void save();
    },
    failure:
      failed && !errors.name && !errors.picture && !errors.file_id ? (
        <Alert color="red">{errorMessage(failed, tc)}</Alert>
      ) : null,
    picture: (tiles: Parameters<typeof PictureFields>[0]["tiles"]): ReactNode => (
      <PictureFields
        page={page}
        tiles={tiles}
        choice={behind}
        error={errors.picture ?? errors.file_id}
        onChange={setBehind}
      />
    ),
    fields: (
      <>
        <TextInput
          data-autofocus
          autoFocus={!page}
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
      </>
    ),
  };
}
