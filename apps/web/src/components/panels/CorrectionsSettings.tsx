"use client";

import { ActionIcon, Button, Checkbox, Collapse, Switch, Tooltip } from "@mantine/core";
import { IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useCorrections, useFiling, useForgetCorrections, type TopicCorrection } from "@/lib/api";
import { CORRECTION_KINDS, useCorrectionsOn, useLearnsFrom, type CorrectionKind } from "@/lib/preferences";
import { useRelativeTime } from "@/lib/time";
import { confirmAction } from "../Confirm";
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

function Learned() {
  const t = useTranslations("corrections.learned");
  const list = useCorrections();
  const forget = useForgetCorrections();
  const notify = useNotify();
  const [all, setAll] = useState(false);
  const found = list.data ?? [];
  const forgetAll = async () => {
    const asked = { message: t("forgetAllConfirm", { count: found.length }), confirmLabel: t("forgetAll") };
    if (await confirmAction({ ...asked, danger: true })) forget.mutate(null, { onError: notify.error });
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
            loading={forget.isPending && forget.variables === null}
            onClick={() => void forgetAll()}
          >
            {t("forgetAll")}
          </Button>
        )}
      </div>
      {list.isLoading ? (
        <ListSkeleton rows={2} />
      ) : found.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {(all ? found : found.slice(0, FIRST)).map((c) => (
            <Line
              key={c.id}
              correction={c}
              busy={forget.isPending && forget.variables === c.id}
              onForget={() => forget.mutate(c.id, { onError: notify.error })}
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

function Line({
  correction: c,
  busy,
  onForget,
}: {
  correction: TopicCorrection;
  busy: boolean;
  onForget: () => void;
}) {
  const t = useTranslations("corrections.learned");
  const ago = useRelativeTime();
  const not = c.refused_title ? t("not", { title: c.refused_title }) : c.refused_new ? t("notNew") : null;
  return (
    <li className="flex items-start gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="min-w-0 flex-1">
        <p className="m-0 line-clamp-2 text-sm [overflow-wrap:anywhere]">{c.request}</p>
        <p className="m-0 mt-0.5 text-xs text-muted [overflow-wrap:anywhere]">
          {[t("goes", { title: c.title }), not, ago(c.created_at)].filter(Boolean).join(" · ")}
        </p>
      </div>
      <Tooltip label={t("forget")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          aria-label={`${t("forget")}: ${c.request.slice(0, 60)}`}
          loading={busy}
          onClick={onForget}
        >
          <IconTrash size={16} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
    </li>
  );
}
