"use client";

import { Switch } from "@mantine/core";
import { useTranslations } from "next-intl";
import { usePythonApps, useSetPythonApps } from "@/lib/api";
import { InfoBadge } from "../../Explain";
import { Card, ListSkeleton, useNotify } from "../ui";

/**
 * Administrators: apps written in Python (ADR-0049). Turning them on makes the server download
 * the Python runtime from its release and check it; turning them off deletes it.
 */
export function PythonAppsCard() {
  const t = useTranslations("apps.python");
  const notify = useNotify();
  const status = usePythonApps();
  const save = useSetPythonApps();
  const s = status.data;
  const busy = s !== undefined && s.enabled && (s.state === "off" || s.state === "downloading");
  const badge = !s ? null : s.enabled && s.state === "ready" ? (
    <InfoBadge info={t("readyInfo")} variant="light" color="green">
      {t("ready")}
    </InfoBadge>
  ) : busy ? (
    <InfoBadge info={t("downloadingInfo")} variant="light" color="blue">
      {t("downloading")}
    </InfoBadge>
  ) : s.enabled && s.state === "failed" ? (
    <InfoBadge info={t("failedWhy")} variant="light" color="red">
      {t("failed")}
    </InfoBadge>
  ) : null;
  return (
    <Card id="apps-python" title={t("title")} intro={t("intro")} actions={badge}>
      {!s ? (
        <ListSkeleton rows={1} />
      ) : (
        <div className="flex flex-col gap-2">
          <Switch
            label={t("label")}
            description={t("hint")}
            checked={s.enabled}
            disabled={save.isPending}
            onChange={(e) =>
              save.mutate(e.currentTarget.checked, {
                onSuccess: () => notify.saved(),
                onError: (err) => notify.error(err),
              })
            }
          />
          {s.enabled && s.state === "failed" && (
            <p className="m-0 text-xs text-red-600 dark:text-red-400" role="alert">
              {t("failedWhy")} {s.error && <code className="break-all">{s.error}</code>}
            </p>
          )}
          {s.enabled && s.state === "failed" && (
            <p className="m-0 text-xs text-muted">{t("byHand", { file: s.file })}</p>
          )}
        </div>
      )}
    </Card>
  );
}
