/** Keeps an answer, or one of its views, on a page of the person (ADR-0260), as on the web. */
import { useState } from "react";
import { useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import { MOST_PAGES, MOST_TILES, piecesOf } from "@bragnan/client/pages";
import { isOwn, mayChange, usePages, useSavePage, useSaveTile, type Page } from "@/pages";
import { useFailure } from "../failure";
import { Actions, Button, Field, Note, Notice } from "../kit";
import { Pick } from "../Pick";
import { Sheet } from "../Sheet";
import { SkeletonRows } from "../Skeleton";

const WHOLE = "whole";
const NEW = "new";

export function PinOnPage({ runId, text, onClose }: { runId: string; text: string; onClose: () => void }) {
  const t = useTranslations("shared.pages.pin");
  const tp = useTranslations("shared.pages");
  const tv = useTranslations("views");
  const failure = useFailure();
  const router = useRouter();
  const pages = usePages();
  const create = useSavePage();
  const add = useSaveTile();
  const [pieces] = useState(() => piecesOf(text));
  const [what, setWhat] = useState(WHOLE);
  const [chosen, setChosen] = useState<string | null>(null);
  const [name, setName] = useState(t("madeName"));
  const [pinned, setPinned] = useState<Page | null>(null);
  const room = (pages.data ?? []).filter((p) => mayChange(p) && p.tiles.length < MOST_TILES);
  const where = chosen ?? room[0]?.id ?? NEW;
  const error = pages.error ?? create.error ?? add.error;
  const pin = async () => {
    const piece = pieces[Number(what)];
    const page = where === NEW ? (await create.mutateAsync({ name: name.trim(), start: "blank" })).id : where;
    // The page is there from now on: trying again puts the answer on it, and makes no other one.
    setChosen(page);
    setPinned(
      await add.mutateAsync({
        page,
        kind: "answer",
        ...(piece?.title && { title: piece.title.slice(0, 120) }),
        config: { text: piece?.text ?? text, run_id: runId } as unknown as Record<string, never>,
      }),
    );
  };
  return (
    <Sheet scrolls open title={t("title")} close={tv("close")} onClose={onClose}>
      {pinned ? (
        <>
          <Note tone="ok">{t("done", { page: pinned.name })}</Note>
          <Button
            label={t("see")}
            onPress={() => {
              onClose();
              router.push({ pathname: "/page/[id]", params: { id: pinned.id } });
            }}
          />
        </>
      ) : pages.isPending ? (
        <SkeletonRows />
      ) : (
        <>
          <Note>{t("intro")}</Note>
          {pieces.length > 0 && (
            <Pick
              titled
              label={t("what")}
              options={[
                { value: WHOLE, label: t("whole") },
                ...pieces.map((p, i) => ({ value: `${i}`, label: p.title ?? t("view", { n: i + 1 }) })),
              ]}
              chosen={[what]}
              onChange={([one]) => setWhat(one ?? WHOLE)}
            />
          )}
          <Pick
            titled
            label={t("where")}
            options={[
              ...room.map((p) => ({
                value: p.id,
                label: p.name,
                note: tp("holds", { count: p.tiles.length }),
              })),
              ...((pages.data ?? []).filter(isOwn).length < MOST_PAGES
                ? [{ value: NEW, label: t("make") }]
                : []),
            ]}
            chosen={[where]}
            onChange={([one]) => setChosen(one ?? NEW)}
          />
          {where === NEW && <Field label={t("name")} value={name} maxLength={80} onChangeText={setName} />}
          {error && <Notice tone="danger">{failure(error)}</Notice>}
          <Actions end>
            <Button
              label={t("do")}
              disabled={where === NEW && !name.trim()}
              busy={create.isPending || add.isPending}
              // What was refused is shown above, from the request itself.
              onPress={() => void pin().catch(() => undefined)}
            />
          </Actions>
        </>
      )}
    </Sheet>
  );
}
