"use client";

import { Button, TextInput } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { MOST_PAGES, MOST_TILES, piecesOf } from "@bragnan/client/pages";
import { errorMessage } from "@/lib/errors";
import { isOwn, mayChange, useAddTile, useCreatePage, usePages, type Page } from "@/lib/pages";
import { useUi } from "@/lib/store";
import { Alert } from "../Alert";
import { SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { ListSkeleton } from "../panels/ui";
import { Select } from "../Select";

const WHOLE = "whole";
const NEW = "new";

/** Keeps an answer, or one of its views, on a page of the person (ADR-0260). */
export function PinOnPage({ runId, text, onClose }: { runId: string; text: string; onClose: () => void }) {
  const t = useTranslations("pages.pin");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const pages = usePages();
  const [pinned, setPinned] = useState<Page | null>(null);
  return (
    <FormModal opened onClose={onClose} title={t("title")} size="md">
      {pinned ? (
        <div className="flex flex-col gap-4">
          <p className="m-0 text-sm" role="status">
            {t("done", { page: pinned.name })}
          </p>
          <FormActions onCancel={onClose}>
            <Button
              data-autofocus
              onClick={() => {
                onClose();
                go({ panel: null, pages: pinned.id });
              }}
            >
              {t("see")}
            </Button>
          </FormActions>
        </div>
      ) : pages.data ? (
        <Choose runId={runId} text={text} pages={pages.data} onPinned={setPinned} onClose={onClose} />
      ) : pages.isError ? (
        <Alert color="red">{errorMessage(pages.error, tc)}</Alert>
      ) : (
        <ListSkeleton rows={2} />
      )}
    </FormModal>
  );
}

function Choose({
  runId,
  text,
  pages,
  onPinned,
  onClose,
}: {
  runId: string;
  text: string;
  pages: Page[];
  onPinned: (page: Page) => void;
  onClose: () => void;
}) {
  const t = useTranslations("pages.pin");
  const tp = useTranslations("pages");
  const tc = useTranslations();
  const create = useCreatePage();
  const add = useAddTile();
  const [pieces] = useState(() => piecesOf(text));
  const [what, setWhat] = useState(WHOLE);
  const room = pages.filter((p) => mayChange(p) && p.tiles.length < MOST_TILES);
  const [where, setWhere] = useState(room[0]?.id ?? NEW);
  const [name, setName] = useState(t("madeName"));
  const error = create.error ?? add.error;
  const pin = async () => {
    const piece = pieces[Number(what)];
    const page = where === NEW ? (await create.mutateAsync({ name: name.trim(), start: "blank" })).id : where;
    // The page is there from now on: trying again puts the answer on it, and makes no other one.
    setWhere(page);
    onPinned(
      await add.mutateAsync({
        page,
        kind: "answer",
        ...(piece?.title && { title: piece.title.slice(0, 120) }),
        config: { text: piece?.text ?? text, run_id: runId } as unknown as Record<string, never>,
      }),
    );
  };
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        // What was refused is shown below, from the request itself.
        void pin().catch(() => undefined);
      }}
    >
      <p className="m-0 text-sm text-muted">{t("intro")}</p>
      {pieces.length > 0 && (
        <Select
          label={t("what")}
          allowDeselect={false}
          value={what}
          data={[
            { value: WHOLE, label: t("whole") },
            ...pieces.map((p, i) => ({ value: `${i}`, label: p.title ?? t("view", { n: i + 1 }) })),
          ]}
          onChange={(v) => setWhat(v ?? WHOLE)}
        />
      )}
      <Select
        data-autofocus
        label={t("where")}
        allowDeselect={false}
        value={where}
        data={[
          ...room.map((p) => ({ value: p.id, label: p.name, hint: tp("holds", { count: p.tiles.length }) })),
          ...(pages.filter(isOwn).length < MOST_PAGES || where === NEW
            ? [{ value: NEW, label: t("make") }]
            : []),
        ]}
        onChange={(v) => setWhere(v ?? NEW)}
      />
      {where === NEW && (
        <TextInput
          label={t("name")}
          required
          maxLength={80}
          value={name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
      )}
      {error && <Alert color="red">{errorMessage(error, tc)}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton disabled={where === NEW && !name.trim()} loading={create.isPending || add.isPending}>
          {t("do")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
