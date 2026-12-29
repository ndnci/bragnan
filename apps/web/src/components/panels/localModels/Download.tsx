"use client";

import { Button, Progress } from "@mantine/core";
import { IconDownload, IconRefresh, IconX } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { Notice } from "@/components/Notice";
import { useCancelLocalModel, useInstallLocalModel } from "@/lib/api";
import type { LocalInstall } from "@/lib/localModels";
import { useSure } from "@/lib/useSure";
import { DisabledReason } from "../../Explain";
import { useNotify } from "../ui";
import { useSizes } from "./Rating";
import { saidHere } from "@/lib/errors";

/** Codes the server leaves on a failed download when this server cannot run the model after all. */
const SERVER_REASONS = ["disk_low", "memory_low", "gpu_needed"] as const;

export function useStopDownload() {
  const t = useTranslations("settings.localModels");
  const notify = useNotify();
  const cancel = useCancelLocalModel();
  const stop = (name: string) =>
    cancel.mutate(name, {
      onError: (e) => {
        if (!(e instanceof ApiError && e.status === 409)) return notify.error(e);
        saidHere(e);
        notify.warn(t("tooLateToStop"));
      },
    });
  return { stop, pending: cancel.isPending };
}

/** Where a download is: waiting, how much has arrived, or why it failed; and what can be done. */
export function Download({ install: i }: { install: LocalInstall }) {
  const t = useTranslations("settings.localModels");
  const tf = useTranslations("errors.fields");
  const { bytes } = useSizes();
  const { stop, pending } = useStopDownload();
  const sure = useSure();
  const again = useInstallLocalModel();
  const notify = useNotify();
  const failed = i.state === "failed";
  const known = SERVER_REASONS.find((r) => r === i.error);

  if (failed)
    return (
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Notice role="alert" className="min-w-0 flex-1 basis-56">
          {t("failed")}{" "}
          <span className="break-words">
            {known ? tf(known) : i.error === "stopped" ? t("failedStopped") : i.error}
          </span>
        </Notice>
        <div className="flex gap-2">
          <Button
            size="compact-sm"
            variant="subtle"
            color="gray"
            loading={pending}
            onClick={() => stop(i.name)}
          >
            {t("dismiss")}
          </Button>
          <Button
            size="compact-sm"
            variant="light"
            leftSection={<IconRefresh size={14} aria-hidden="true" />}
            loading={again.isPending}
            onClick={() =>
              again.mutate(i.address ? { address: i.address } : { id: i.name }, { onError: notify.error })
            }
          >
            {t("retry")}
          </Button>
        </div>
      </div>
    );

  const waiting = i.state === "waiting";
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <div className="flex min-w-0 flex-1 basis-56 flex-col gap-1">
        <Progress
          value={waiting ? 100 : (i.percent ?? 0)}
          striped={waiting}
          animated={waiting}
          color={waiting ? "gray" : "accent"}
          size="sm"
          aria-label={t("downloading", { name: i.name })}
        />
        <span className="text-[11px] text-muted">
          {waiting
            ? t("waiting")
            : i.total
              ? t("received", {
                  percent: i.percent ?? 0,
                  done: bytes(i.received ?? 0),
                  total: bytes(i.total),
                })
              : t("percent", { percent: i.percent ?? 0 })}
        </span>
      </div>
      <Button
        size="compact-sm"
        variant="default"
        leftSection={<IconX size={14} aria-hidden="true" />}
        loading={pending}
        onClick={() => void sure("download", { name: i.name }, () => stop(i.name))}
      >
        {t("cancel")}
      </Button>
    </div>
  );
}

/** Asks for a model; off, with the reason, when this server cannot run it. */
export function DownloadButton({ id, size, reason }: { id: string; size: string; reason: string | null }) {
  const t = useTranslations("settings.localModels");
  const install = useInstallLocalModel();
  const sure = useSure();
  const notify = useNotify();
  return (
    <DisabledReason reason={reason}>
      <Button
        size="compact-sm"
        variant="light"
        leftSection={<IconDownload size={14} aria-hidden="true" />}
        disabled={reason !== null}
        loading={install.isPending}
        aria-label={t("downloadName", { name: id })}
        onClick={() =>
          void sure("localModel", { name: id, size }, () => install.mutate({ id }, { onError: notify.error }))
        }
      >
        {t("download")}
      </Button>
    </DisabledReason>
  );
}
