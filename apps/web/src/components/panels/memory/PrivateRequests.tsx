"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { IconArrowUpRight, IconSpy, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useDeletePrivate, usePrivateRequests } from "@/lib/api";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { confirmAction } from "../../Confirm";
import { useNotify } from "../ui";

/** The private conversations that are still there: open one again, or delete them before their time. */
export function PrivateRequests() {
  const t = useTranslations("private");
  const list = usePrivateRequests().data?.conversations ?? [];
  const remove = useDeletePrivate();
  const go = useUi((s) => s.go);
  const ago = useRelativeTime();
  const notify = useNotify();
  if (list.length === 0) return null;
  const forget = async (id: string | null) => {
    if (!(await confirmAction({ message: t("deleteSure"), confirmLabel: t("deleteNow"), danger: true })))
      return;
    remove.mutate(id, { onError: notify.error });
  };
  return (
    <section
      aria-label={t("left")}
      data-testid="private-left"
      className="flex flex-col gap-2 rounded-xl border border-line p-3"
    >
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 flex-1 text-sm font-medium">{t("left")}</span>
        {list.length > 1 && (
          <Button
            size="compact-xs"
            variant="subtle"
            color="red"
            leftSection={<IconTrash size={13} aria-hidden="true" />}
            onClick={() => void forget(null)}
          >
            {t("deleteAll")}
          </Button>
        )}
      </div>
      <ul className="m-0 flex max-h-60 list-none flex-col gap-1 overflow-y-auto p-0">
        {list.map((c) => (
          <li key={c.conversation_id} className="flex items-center gap-2 text-xs">
            <IconSpy size={14} className="shrink-0 text-accent" aria-hidden="true" />
            <span className="min-w-0 flex-1">
              {t(`chip.${c.private as "with_memory" | "blank"}`)}
              <span className="block text-muted">
                {t("when", { last: ago(c.last_at), gone: ago(c.deleted_at) })}
              </span>
            </span>
            {c.run_id && (
              <Tooltip label={t("open")}>
                <ActionIcon
                  size="sm"
                  variant="subtle"
                  color="gray"
                  aria-label={t("open")}
                  onClick={() => go({ panel: null, request: c.run_id ?? undefined })}
                >
                  <IconArrowUpRight size={14} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            )}
            <Tooltip label={t("deleteNow")}>
              <ActionIcon
                size="sm"
                variant="subtle"
                color="red"
                aria-label={t("deleteNow")}
                onClick={() => void forget(c.conversation_id)}
              >
                <IconTrash size={14} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </li>
        ))}
      </ul>
    </section>
  );
}
