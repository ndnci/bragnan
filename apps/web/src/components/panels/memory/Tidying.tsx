"use client";

import type { Schemas } from "@bragnan/sdk";
import { Button, Textarea } from "@mantine/core";
import { IconArrowMerge, IconSparkles } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { useAnswerTidying, useLookOverMemory, useTidying, useUndoTidying } from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { InfoBadge, Explained } from "../../Explain";
import { Card, Empty, useNotify } from "../ui";

type Proposal = Schemas["MemoryTidy"];

/** What Bragnan proposes to put together or to forget (ADR-0191), above the memories. */
export function Tidying() {
  const tips = useTranslations("tips");
  const t = useTranslations("memory.tidy");
  const tidying = useTidying();
  const look = useLookOverMemory();
  const notify = useNotify();
  const data = tidying.data;
  if (!data) return null;
  const waiting = data.proposals.filter((p) => p.status === "proposed");
  const done = data.proposals.filter((p) => p.status === "done");
  // Turned off, with nothing left to answer or to take apart.
  if (!data.on && data.proposals.length === 0) return null;
  return (
    <Card
      id="tidy-title"
      title={t("title")}
      intro={waiting.length > 0 ? t("intro") : done.length > 0 ? t("introDone") : undefined}
      actions={
        data.on && (
          <Explained info={tips("tidy.look")}>
            <Button
              size="compact-sm"
              variant="default"
              leftSection={<IconSparkles size={14} aria-hidden="true" />}
              loading={look.isPending || data.looking}
              onClick={() => look.mutate(undefined, { onError: notify.error })}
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
        data.proposals.length === 0 && <Empty>{t("nothing")}</Empty>
      )}
      {data.proposals.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {waiting.map((p) => (
            <Waiting key={p.id} proposal={p} />
          ))}
          {done.map((p) => (
            <Done key={p.id} proposal={p} />
          ))}
        </ul>
      )}
    </Card>
  );
}

function Said({ proposal: p }: { proposal: Proposal }) {
  const t = useTranslations("memory");
  const format = useFormatter();
  return (
    <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
      {p.memories.map((m) => (
        <li key={m.id} className="border-s-2 border-line ps-3">
          <p className="m-0 text-sm">{m.content}</p>
          <p className="m-0 text-[11px] text-muted">
            {t(`authors.${m.author as "user" | "agent" | "document" | "import"}`)}
            {" · "}
            {format.dateTime(new Date(m.observed_at), { dateStyle: "medium" })}
          </p>
        </li>
      ))}
    </ul>
  );
}

function Waiting({ proposal: p }: { proposal: Proposal }) {
  const tips = useTranslations("tips");
  const t = useTranslations("memory.tidy");
  const tc = useTranslations();
  const answer = useAnswerTidying();
  const notify = useNotify();
  const [text, setText] = useState(p.content ?? "");
  const merge = p.kind === "merge";
  const errs = fieldErrors(answer.error, tc);
  const say = (accept: boolean) =>
    answer.mutate(
      { id: p.id, accept, content: accept && merge ? text : undefined },
      {
        onError: (e) => {
          if (!fieldErrors(e, tc).content) notify.error(e);
        },
        onSuccess: () => notify.saved(t(accept ? (merge ? "merged" : "forgotten") : "kept")),
      },
    );
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      <p className="m-0 text-xs font-medium text-muted">{t(p.why as "same" | "past" | "unsure")}</p>
      <Said proposal={p} />
      {merge && (
        <Textarea
          size="sm"
          autosize
          minRows={1}
          maxRows={6}
          label={t("asOne")}
          value={text}
          error={errs.content}
          onChange={(e) => setText(e.currentTarget.value)}
        />
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <Explained info={tips(merge ? "tidy.apart" : "tidy.keep")}>
          <Button size="compact-sm" variant="default" disabled={answer.isPending} onClick={() => say(false)}>
            {t(merge ? "apart" : "keep")}
          </Button>
        </Explained>
        <Explained info={tips(merge ? "tidy.merge" : "tidy.forget")}>
          <Button
            size="compact-sm"
            color={merge ? undefined : "red"}
            loading={answer.isPending}
            onClick={() => say(true)}
          >
            {t(merge ? "merge" : "forget")}
          </Button>
        </Explained>
      </div>
    </li>
  );
}

function Done({ proposal: p }: { proposal: Proposal }) {
  const tips = useTranslations("tips");
  const t = useTranslations("memory.tidy");
  const undo = useUndoTidying();
  const notify = useNotify();
  return (
    <li className="flex flex-col gap-2 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex items-start gap-3">
        <IconArrowMerge size={16} className="mt-0.5 shrink-0 text-muted" aria-hidden="true" />
        <p className="m-0 min-w-0 flex-1 text-sm">{p.content}</p>
        <InfoBadge info={t("doneInfo")} size="xs" variant="light" color="accent">
          {t(p.by_itself ? "doneByItself" : "done")}
        </InfoBadge>
      </div>
      <Said proposal={p} />
      <div className="flex justify-end">
        <Explained info={tips("tidy.undo")}>
          <Button
            size="compact-xs"
            variant="default"
            loading={undo.isPending}
            onClick={() =>
              undo.mutate(p.id, { onError: notify.error, onSuccess: () => notify.saved(t("undone")) })
            }
          >
            {t("undo")}
          </Button>
        </Explained>
      </div>
    </li>
  );
}
