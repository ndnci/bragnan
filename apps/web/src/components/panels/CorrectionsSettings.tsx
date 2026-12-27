"use client";

import { ActionIcon, Button, Checkbox, Collapse, Switch, Tooltip } from "@mantine/core";
import { IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  useCorrections,
  useFiling,
  useForgetCorrections,
  useForgetHabits,
  useHabits,
  type Habit,
} from "@/lib/api";
import { CORRECTION_KINDS, useCorrectionsOn, useLearnsFrom, type CorrectionKind } from "@/lib/preferences";
import { useRelativeTime } from "@/lib/time";
import { useSure } from "@/lib/useSure";
import { confirmAction } from "../Confirm";
import { HabitProposals } from "../HabitProposals";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

/** How many are in sight before the others are asked for. */
const FIRST = 5;

/**
 * What the person corrects by hand teaches Bragnan (ADR-0134): one switch for all of it, what it learns from
 * right under it, and what it learned, which can be read and removed even when it is turned off.
 */
export function CorrectionsSettings() {
  const t = useTranslations("corrections");
  const [on, setOn] = useCorrectionsOn();
  return (
    <Card id="corrections" title={t("title")} intro={t("about")}>
      <div className="flex max-w-xl flex-col gap-3">
        <Switch
          label={t("all.label")}
          description={t("all.help")}
          checked={on}
          onChange={(e) => setOn(e.currentTarget.checked)}
          data-testid="corrections-switch"
        />
        <Collapse expanded={on}>
          <div className="flex flex-col gap-3 ps-12" role="group" aria-label={t("from")}>
            {CORRECTION_KINDS.map((kind) => (
              <Kind key={kind} kind={kind} />
            ))}
          </div>
        </Collapse>
      </div>
      {on && <HabitProposals />}
      <Learned />
    </Card>
  );
}

function Kind({ kind }: { kind: CorrectionKind }) {
  const t = useTranslations("corrections");
  const [on, setOn] = useLearnsFrom(kind);
  const filing = useFiling();
  const useless = kind === "topics" && filing.data?.mode === "off";
  return (
    <Checkbox
      label={t(`${kind}.label`)}
      description={useless ? `${t(`${kind}.help`)} ${t("topics.filingOff")}` : t(`${kind}.help`)}
      checked={on}
      onChange={(e) => setOn(e.currentTarget.checked)}
      data-testid={`corrections-${kind}`}
    />
  );
}

/** One line of what was learned, whatever taught it. */
interface Line {
  id: string;
  about: string;
  said: (string | null)[];
  at: string;
  topic: boolean;
  /** What Bragnan wrote and what was sent, of an email. */
  texts?: { written: string; sent: string };
}

/** The topics and everything else in one list, the latest first. */
function useLines(): { lines: Line[]; loading: boolean } {
  const t = useTranslations("corrections.learned");
  const priority = useTranslations("tasks.priorities");
  const topics = useCorrections();
  const habits = useHabits();
  const said = (h: Habit): (string | null)[] => {
    switch (h.field) {
      case "folder":
        return [
          h.after ? t("goes", { title: h.after }) : t("top"),
          h.before ? t("not", { title: h.before }) : null,
        ];
      case "list":
        return [
          h.after ? t("list", { title: h.after }) : t("noList"),
          h.before ? t("not", { title: h.before }) : null,
        ];
      case "labels":
        return [h.after ? t("labels", { names: h.after }) : t("noLabels")];
      case "priority":
        return [t("priority", { name: priority((h.after ?? "0") as "0") })];
      default:
        return [t("draft")];
    }
  };
  const lines = [
    ...(topics.data ?? []).map((c): Line => ({
      id: c.id,
      about: c.request,
      said: [
        t("goes", { title: c.title }),
        c.refused_title ? t("not", { title: c.refused_title }) : c.refused_new ? t("notNew") : null,
      ],
      at: c.created_at,
      topic: true,
    })),
    ...(habits.data?.learned ?? []).map((h): Line => ({
      id: h.id,
      about: h.about,
      said: said(h),
      at: h.created_at,
      topic: false,
      texts: h.kind === "draft" ? { written: h.before ?? "", sent: h.after ?? "" } : undefined,
    })),
  ].sort((a, b) => b.at.localeCompare(a.at));
  return { lines, loading: topics.isLoading || habits.isLoading };
}

function Learned() {
  const t = useTranslations("corrections.learned");
  const { lines: found, loading } = useLines();
  const topics = useForgetCorrections();
  const sure = useSure();
  const habits = useForgetHabits();
  const notify = useNotify();
  const [all, setAll] = useState(false);
  const busy = (id: string | null) =>
    [topics, habits].some((forget) => forget.isPending && forget.variables === id);
  const forgetAll = async () => {
    const asked = { message: t("forgetAllConfirm", { count: found.length }), confirmLabel: t("forgetAll") };
    if (!(await confirmAction({ ...asked, danger: true }))) return;
    topics.mutate(null, { onError: notify.error });
    habits.mutate(null, { onError: notify.error });
  };
  return (
    <div className="flex flex-col gap-2" data-testid="corrections-learned">
      <div className="flex min-h-7 flex-wrap items-center justify-between gap-2">
        <h4 className="m-0 text-sm font-medium">{t("title")}</h4>
        {found.length > 1 && (
          <Button
            size="compact-xs"
            variant="subtle"
            color="red"
            loading={busy(null)}
            onClick={() => void forgetAll()}
          >
            {t("forgetAll")}
          </Button>
        )}
      </div>
      {loading ? (
        <ListSkeleton rows={2} />
      ) : found.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {(all ? found : found.slice(0, FIRST)).map((line) => (
            <LearnedLine
              key={line.id}
              line={line}
              busy={busy(line.id)}
              onForget={() =>
                void sure("correction", {}, () =>
                  (line.topic ? topics : habits).mutate(line.id, { onError: notify.error }),
                )
              }
            />
          ))}
        </ul>
      )}
      {found.length > FIRST && !all && (
        <Button size="compact-sm" variant="subtle" className="-ms-2 self-start" onClick={() => setAll(true)}>
          {t("more", { count: found.length })}
        </Button>
      )}
    </div>
  );
}

function LearnedLine({ line, busy, onForget }: { line: Line; busy: boolean; onForget: () => void }) {
  const t = useTranslations("corrections.learned");
  const ago = useRelativeTime();
  const [open, setOpen] = useState(false);
  return (
    <li className="flex items-start gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="min-w-0 flex-1">
        <p className="m-0 line-clamp-2 text-sm [overflow-wrap:anywhere]">{line.about}</p>
        <p className="m-0 mt-0.5 text-xs text-muted [overflow-wrap:anywhere]">
          {[...line.said, ago(line.at)].filter(Boolean).join(" · ")}
        </p>
        {line.texts && (
          <>
            <Button
              size="compact-xs"
              variant="subtle"
              className="-ms-2 mt-1"
              aria-expanded={open}
              onClick={() => setOpen((v) => !v)}
            >
              {t("both")}
            </Button>
            <Collapse expanded={open}>
              <div className="mt-1 grid gap-2 sm:grid-cols-2">
                {(["written", "sent"] as const).map((which) => (
                  <figure key={which} className="m-0 min-w-0 rounded-lg border border-line p-2">
                    <figcaption className="text-xs font-medium text-muted">{t(which)}</figcaption>
                    <p className="m-0 mt-1 whitespace-pre-wrap text-xs [overflow-wrap:anywhere]">
                      {line.texts?.[which]}
                    </p>
                  </figure>
                ))}
              </div>
            </Collapse>
          </>
        )}
      </div>
      <Tooltip label={t("forget")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          aria-label={`${t("forget")}: ${line.about.slice(0, 60)}`}
          loading={busy}
          onClick={onForget}
        >
          <IconTrash size={16} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
    </li>
  );
}
