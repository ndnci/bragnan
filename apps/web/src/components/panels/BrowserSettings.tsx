"use client";

import { Button, NumberInput, SegmentedControl } from "@mantine/core";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { useBrowserSettings, useDeleteBrowserRecordings, useSetBrowserSettings } from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { rich } from "@/lib/rich";
import { Card, useNotify } from "./ui";

/**
 * Browser recordings (BR-003): off by default; with captures on, a picture of the page after each
 * of the assistant's browser steps is kept in Files for the chosen days, then deleted for good.
 * Shown only when the instance offers the browser.
 */
export function BrowserSettings() {
  const { data } = useBrowserSettings();
  if (!data?.available) return null;
  return <BrowserForm key={`${data.recording}-${data.retention_days}`} initial={data} />;
}

function BrowserForm({
  initial,
}: {
  initial: { recording: "off" | "captures"; retention_days: number; kept: number; kept_bytes: number };
}) {
  const t = useTranslations("browserSettings");
  const tc = useTranslations();
  const format = useFormatter();
  const notify = useNotify();
  const save = useSetBrowserSettings();
  const remove = useDeleteBrowserRecordings();
  const [recording, setRecording] = useState(initial.recording);
  const [days, setDays] = useState<number | string>(initial.retention_days);
  const errs = fieldErrors(save.error, tc);
  return (
    <Card id="browser-settings" title={t("title")} intro={t("intro")}>
      <SegmentedControl
        aria-label={t("recording")}
        value={recording}
        onChange={(v) => setRecording(v as typeof recording)}
        data={[
          { value: "off", label: t("off") },
          { value: "captures", label: t("captures") },
        ]}
        className="self-start"
      />
      <p className="m-0 text-xs text-muted" data-testid="browser-recording-hint">
        {recording === "off" ? t("offHint") : t.rich("capturesHint", rich)}
      </p>
      {recording === "captures" && (
        <p className="m-0 rounded-xl border border-warn/40 p-3 text-xs" role="note">
          {t("warning")}
        </p>
      )}
      <NumberInput
        label={t("days")}
        description={t("daysHint")}
        min={1}
        max={365}
        value={days}
        onChange={setDays}
        error={errs.retention_days}
        className="max-w-[200px]"
      />
      <div className="flex flex-wrap items-center gap-3">
        <Button
          loading={save.isPending}
          onClick={() =>
            save.mutate(
              { recording, retention_days: Number(days) },
              { onSuccess: () => notify.saved(), onError: notify.error },
            )
          }
        >
          {tc("common.save")}
        </Button>
        <p className="m-0 text-xs text-muted" data-testid="browser-recordings-kept">
          {t("kept", {
            count: initial.kept,
            size: format.number(initial.kept_bytes / 2 ** 20, {
              style: "unit",
              unit: "megabyte",
              maximumFractionDigits: 1,
            }),
          })}
        </p>
        {initial.kept > 0 && (
          <Button
            variant="default"
            color="red"
            loading={remove.isPending}
            onClick={async () => {
              const asked = {
                message: t("deleteConfirm", { count: initial.kept }),
                confirmLabel: t("delete"),
              };
              if (!(await confirmAction(asked))) return;
              remove.mutate(undefined, {
                onSuccess: (r) => notify.saved(t("deleted", { count: r.deleted })),
                onError: notify.error,
              });
            }}
          >
            {t("delete")}
          </Button>
        )}
      </div>
    </Card>
  );
}
