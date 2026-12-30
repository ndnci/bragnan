"use client";

import type { Schemas } from "@bragnan/sdk";
import { Button, Textarea } from "@mantine/core";
import { IconBookmark, IconMoonStars } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { useAnswerFind, useFinds, useReadDayAgain, useUndoFind } from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { Explained, InfoBadge } from "../../Explain";
import { Card, Empty, useNotify } from "../ui";

type Find = Schemas["MemoryFind"];

/** What Bragnan found when it read the day again at night (ADR-0256), above the memories. */
export function Found() {
  const tips = useTranslations("tips");
  const t = useTranslations("memory.found");
  const finds = useFinds();
  const read = useReadDayAgain();
  const notify = useNotify();
  const data = finds.data;
  // Turned off, with nothing left to answer or to take back.
  if (!data || (!data.on && data.finds.length === 0)) return null;
  const waits = data.finds.some((f) => f.status === "proposed");
  return (
    <Card
      id="found-title"
      title={t("title")}
      intro={waits ? t("intro") : data.finds.length > 0 ? t("introKept") : undefined}
      actions={
        data.on && (
          <Explained info={tips("found.look")}>
            <Button
              size="compact-sm"
              variant="default"
              leftSection={<IconMoonStars size={14} aria-hidden="true" />}
              loading={read.isPending || data.looking}
              onClick={() => read.mutate(undefined, { onError: notify.error })}
            >
              {t("look")}
            </Button>
          </Explained>
        )
      }
    >
      {data.looking ? (
        <p className="m-0 text-xs text-muted" role="status">
          {t("looking")}
        </p>
      ) : (
        data.finds.length === 0 && <Empty>{t("nothing")}</Empty>
      )}
      {data.finds.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {data.finds.map((f) =>
            f.status === "proposed" ? <Waiting key={f.id} find={f} /> : <Kept key={f.id} find={f} />,
          )}
        </ul>
      )}
    </Card>
  );
}

/** The person's own words, and when they wrote them. */
function Wrote({ find: f }: { find: Find }) {
  const t = useTranslations("memory.found");
  const format = useFormatter();
  return (
    <p className="m-0 border-s-2 border-line ps-3 text-xs text-muted">
      {t("wrote", { date: format.dateTime(new Date(f.said_at), { dateStyle: "medium" }), quote: f.quote })}
    </p>
  );
}

function Waiting({ find: f }: { find: Find }) {
  const tips = useTranslations("tips");
  const t = useTranslations("memory.found");
  const tc = useTranslations();
  const answer = useAnswerFind();
  const notify = useNotify();
  const [text, setText] = useState(f.content);
  const errs = fieldErrors(answer.error, tc);
  const say = (accept: boolean) =>
    answer.mutate(
      { id: f.id, accept, content: accept ? text : undefined },
      {
        onError: (e) => {
          if (!fieldErrors(e, tc).content) notify.error(e);
        },
        onSuccess: () => notify.saved(t(accept ? "saved" : "dropped")),
      },
    );
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <Wrote find={f} />
        </div>
        <InfoBadge info={t("waitsInfo")} size="xs" variant="light" color="yellow">
          {t("waits")}
        </InfoBadge>
      </div>
      <Textarea
        size="sm"
        autosize
        minRows={1}
        maxRows={6}
        label={t("asRemembered")}
        value={text}
        error={errs.content}
        onChange={(e) => setText(e.currentTarget.value)}
      />
      <div className="flex flex-wrap justify-end gap-2">
        <Explained info={tips("found.drop")}>
          <Button size="compact-sm" variant="default" disabled={answer.isPending} onClick={() => say(false)}>
            {t("drop")}
          </Button>
        </Explained>
        <Explained info={tips("found.keep")}>
          <Button size="compact-sm" loading={answer.isPending} onClick={() => say(true)}>
            {t("keep")}
          </Button>
        </Explained>
      </div>
    </li>
  );
}

function Kept({ find: f }: { find: Find }) {
  const tips = useTranslations("tips");
  const t = useTranslations("memory.found");
  const undo = useUndoFind();
  const notify = useNotify();
  return (
    <li className="flex flex-col gap-2 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex items-start gap-3">
        <IconBookmark size={16} className="mt-0.5 shrink-0 text-muted" aria-hidden="true" />
        <p className="m-0 min-w-0 flex-1 text-sm">{f.content}</p>
        <InfoBadge info={t("keptInfo")} size="xs" variant="light" color="accent">
          {t(f.by_itself ? "keptByItself" : "kept")}
        </InfoBadge>
      </div>
      <Wrote find={f} />
      {f.instead_of && (
        <p className="m-0 text-xs text-muted">{t("insteadOf", { before: f.instead_of })}</p>
      )}
      <div className="flex justify-end">
        <Explained info={tips("found.undo")}>
          <Button
            size="compact-xs"
            variant="default"
            loading={undo.isPending}
            onClick={() =>
              undo.mutate(f.id, { onError: notify.error, onSuccess: () => notify.saved(t("undone")) })
            }
          >
            {t("undo")}
          </Button>
        </Explained>
      </div>
    </li>
  );
}
