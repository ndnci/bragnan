"use client";

import { Button, Group } from "@mantine/core";
import { IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { confirmAction } from "@/components/Confirm";
import { useDeleteAutomation, type Automation } from "@/lib/api";
import { useKeptText } from "@/lib/kept";
import { useUi } from "@/lib/store";
import { Notice } from "../../Notice";
import { WrittenTile } from "../../pages/WrittenTile";
import { Card, PanelSkeleton, useNotify } from "../ui";

/** A text kept up to date on a page (ADR-0307), among the automations: what it says and costs, and the way to its page, where it is
 *  changed. */
export function OnPage({ automation, onClose }: { automation: Automation; onClose: () => void }) {
  const t = useTranslations("pages.written");
  const ta = useTranslations("automations");
  const tc = useTranslations("common");
  const notify = useNotify();
  const go = useUi((s) => s.go);
  const remove = useDeleteAutomation();
  const read = useKeptText(automation.id);
  const pages = read.data?.text.pages;
  return (
    <Card id="automation-on-page" title={automation.name} intro={t("onPage")}>
      {read.isPending ? <PanelSkeleton rows={1} /> : <WrittenTile id={automation.id} />}
      {pages?.length === 0 && <Notice tone="warn">{t("noPage")}</Notice>}
      <Group gap="xs">
        {pages?.map((p) => (
          <Button key={p.id} variant="light" onClick={() => go({ panel: null, pages: p.id })}>
            {t("open", { page: p.name })}
          </Button>
        ))}
        <Button variant="default" onClick={onClose}>
          {tc("back")}
        </Button>
        <Button
          variant="subtle"
          color="red"
          leftSection={<IconTrash size={14} aria-hidden="true" />}
          loading={remove.isPending}
          onClick={async () => {
            if (
              !(await confirmAction({
                message: ta("deleteConfirm", { name: automation.name }),
                confirmLabel: tc("delete"),
              }))
            )
              return;
            remove.mutate(automation.id, { onSuccess: onClose, onError: notify.error });
          }}
        >
          {tc("delete")}
        </Button>
      </Group>
    </Card>
  );
}
