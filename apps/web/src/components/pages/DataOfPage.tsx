"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { IconPencil, IconPlus, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { createElement, useState } from "react";
import { MOST_VALUES } from "@bragnan/client/values";
import { isOwn, type Page } from "@/lib/pages";
import { useDeleteValue, useMyValues, useUpdateValue, type PageValue } from "@/lib/values";
import { useSure } from "@/lib/useSure";
import { DisabledReason, Explained, InfoBadge } from "../Explain";
import { Notice } from "../Notice";
import { useNotify } from "../panels/ui";
import { usePageData, useWriteValue } from "./data";
import { ReadingOf } from "./Reading";
import { kindIcon, ValueWindow } from "./ValueWindow";

/** The data the widgets of a page share: what each is worth, where it comes from, and what to do with it. */
export function DataOfPage({ page }: { page: Page }) {
  const t = useTranslations("pages.data");
  const tips = useTranslations("tips.pages");
  const own = isOwn(page);
  const here = usePageData().values as readonly PageValue[];
  const mine = useMyValues(own).data ?? [];
  const elsewhere = mine.filter((v) => !here.some((h) => h.id === v.id));
  const [open, setOpen] = useState<PageValue | "new" | null>(null);
  const full = mine.length >= MOST_VALUES;
  return (
    <div className="flex flex-col gap-4">
      <p className="m-0 text-sm text-muted">{own ? t("intro") : t("introSeen")}</p>
      {here.length > 0 ? (
        <List values={here} own={own} onEdit={setOpen} label={t("title")} />
      ) : (
        <p className="m-0 rounded-xl border border-dashed border-line px-4 py-6 text-center text-sm text-muted">
          {t("none")}
        </p>
      )}
      {own && (
        <DisabledReason
          reason={full ? t("full", { max: MOST_VALUES }) : null}
          info={tips("dataNew")}
          className="self-start"
        >
          <Button
            variant="light"
            disabled={full}
            leftSection={<IconPlus size={16} aria-hidden="true" />}
            onClick={() => setOpen("new")}
          >
            {t("new")}
          </Button>
        </DisabledReason>
      )}
      {elsewhere.length > 0 && (
        <section className="flex flex-col gap-2" aria-label={t("elsewhere")}>
          <h3 className="m-0 text-sm font-medium">{t("elsewhere")}</h3>
          <List values={elsewhere} own page={page.id} onEdit={setOpen} label={t("elsewhere")} />
        </section>
      )}
      {open && (
        <ValueWindow value={open === "new" ? undefined : open} page={page.id} onClose={() => setOpen(null)} />
      )}
    </div>
  );
}

function List({
  values,
  own,
  page,
  label,
  onEdit,
}: {
  values: readonly PageValue[];
  own: boolean;
  /** They are not on this page: each can be put on it. */
  page?: string;
  label: string;
  onEdit: (value: PageValue) => void;
}) {
  const t = useTranslations("pages.data");
  const tips = useTranslations("tips.pages");
  const write = useWriteValue();
  const notify = useNotify();
  const sure = useSure();
  const remove = useDeleteValue();
  const update = useUpdateValue();
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={label}>
      {values.map((v) => (
        <li key={v.id} className="flex flex-col gap-2 rounded-xl border border-line px-3 py-2.5">
          <div className="flex items-center gap-3">
            <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-[color-mix(in_srgb,var(--accent)_14%,transparent)] text-accent">
              {createElement(kindIcon(v.kind), { size: 18, stroke: 1.7, "aria-hidden": true })}
            </span>
            <span className="min-w-0 flex-1">
              <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
                <span className="truncate text-sm font-medium" dir="auto">
                  {v.label}
                </span>
                {v.source && (
                  <InfoBadge
                    size="xs"
                    variant="light"
                    color="accent"
                    tt="none"
                    info={v.reading ? t("api.badgeAbout") : t("workedOutAbout")}
                  >
                    {v.reading ? t("api.badge") : t("workedOut")}
                  </InfoBadge>
                )}
              </span>
              <span className="block truncate text-xs text-muted" dir="auto">
                {write(v) ?? t("nothing")}
              </span>
              {own && (
                <span className="block break-words text-xs text-muted">
                  <code dir="ltr">{`{{${v.name}}}`}</code>
                  {" · "}
                  {v.everywhere ? t("onEvery") : t("onSome", { count: v.pages.length })}
                </span>
              )}
            </span>
            {own && page && (
              <Explained info={tips("dataHere")}>
                <Button
                  size="compact-sm"
                  variant="light"
                  loading={update.isPending && update.variables?.id === v.id}
                  onClick={() =>
                    update.mutate(
                      { id: v.id, everywhere: false, pages: [...v.pages, page] },
                      { onError: notify.error },
                    )
                  }
                >
                  {t("here")}
                </Button>
              </Explained>
            )}
            {own && (
              <>
                <Tooltip label={t("edit", { name: v.label })}>
                  <ActionIcon
                    variant="subtle"
                    color="gray"
                    aria-label={t("edit", { name: v.label })}
                    onClick={() => onEdit(v)}
                  >
                    <IconPencil size={16} aria-hidden="true" />
                  </ActionIcon>
                </Tooltip>
                <Tooltip label={t("delete", { name: v.label })}>
                  <ActionIcon
                    variant="subtle"
                    color="gray"
                    aria-label={t("delete", { name: v.label })}
                    onClick={() =>
                      void sure("pageValue", { name: v.label, count: v.used_on.length }, () =>
                        remove.mutate(v.id, { onError: notify.error }),
                      )
                    }
                  >
                    <IconTrash size={16} aria-hidden="true" />
                  </ActionIcon>
                </Tooltip>
              </>
            )}
          </div>
          {v.problem && <Notice tone="warn">{t(`problem.${v.problem}`)}</Notice>}
          {v.reading && <ReadingOf value={v} always />}
        </li>
      ))}
    </ul>
  );
}
