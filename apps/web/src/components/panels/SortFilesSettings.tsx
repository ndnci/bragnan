"use client";

import { Button, Switch } from "@mantine/core";
import { IconFolder, IconFolderSymlink } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useFilePlaces, useTidyFiles } from "@/lib/api";
import { usePutAway } from "@/lib/preferences";
import { useUi } from "@/lib/store";
import { confirmAction } from "../Confirm";
import { Card, useNotify } from "./ui";

/** Whether what Bragnan makes and what is sent to it have a folder each (ADR-0228), in the person's own space. */
export function SortFilesSettings() {
  const t = useTranslations("files.tidy");
  const notify = useNotify();
  const [on, setOn] = usePutAway();
  const places = useFilePlaces().data;
  const tidy = useTidyFiles();
  const go = useUi((s) => s.go);
  const folders = [places?.made, places?.sent].filter((f) => !!f);
  const loose = places?.loose ?? 0;
  return (
    <Card id="files-tidy" title={t("title")} intro={t("about")}>
      <div className="flex flex-col items-start gap-3">
        <Switch
          className="max-w-xl"
          label={t("label")}
          description={t("help")}
          checked={on}
          onChange={(e) => setOn(e.currentTarget.checked)}
          data-testid="sort-files"
        />
        {folders.length > 0 && (
          <div className="flex flex-wrap gap-2">
            {folders.map((f) => (
              <Button
                key={f.id}
                size="xs"
                variant="default"
                leftSection={<IconFolder size={14} aria-hidden="true" />}
                onClick={() => go({ panel: "files", folder: f.id })}
              >
                {f.name}
              </Button>
            ))}
          </div>
        )}
        {on && loose > 0 && (
          <Button
            size="xs"
            variant="light"
            color="accent"
            leftSection={<IconFolderSymlink size={14} aria-hidden="true" />}
            loading={tidy.isPending}
            onClick={async () => {
              const asked = {
                message: t("confirm", { count: loose }),
                confirmLabel: t("move"),
                danger: false,
              };
              if (!(await confirmAction(asked))) return;
              tidy.mutate(undefined, {
                onSuccess: ({ files }) => notify.saved(t("moved", { count: files })),
                onError: notify.error,
              });
            }}
          >
            {t("now", { count: loose })}
          </Button>
        )}
      </div>
    </Card>
  );
}
