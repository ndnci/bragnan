"use client";

import { ApiError } from "@bragnan/sdk";
import { Modal } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useTranslations } from "next-intl";
import { useRunSight } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useRelativeTime } from "@/lib/time";

/**
 * What the assistant saw last of the person's own screen (ADR-0147), while it works on the request: the very picture
 * its model was given, with the windows that were covered. Nothing of it is kept once the request ended.
 */
export function SeenScreen({
  runId,
  opened,
  onClose,
}: {
  runId: string;
  opened: boolean;
  onClose: () => void;
}) {
  const t = useTranslations("sight");
  const tc = useTranslations();
  const when = useRelativeTime();
  const sight = useRunSight(runId, opened);
  const seen = sight.data;
  const gone = sight.error instanceof ApiError && sight.error.status === 404;
  return (
    <Modal
      opened={opened}
      onClose={onClose}
      size="min(1320px, 96vw)"
      radius="lg"
      closeButtonProps={{ "aria-label": tc("common.close") }}
      title={<span className="text-lg font-semibold">{t("title")}</span>}
    >
      <div className="flex flex-col gap-3" data-testid="seen-screen">
        {sight.isError && !gone && <Alert color="red">{errorMessage(sight.error, tc)}</Alert>}
        {seen && !gone ? (
          <>
            <p className="m-0 text-xs text-muted" aria-live="polite">
              {t("seen", {
                computer: seen.computer ?? tc("computers.unnamed"),
                date: when(seen.seen_at),
              })}
            </p>
            {/* eslint-disable-next-line @next/next/no-img-element -- a data: URL */}
            <img
              src={`data:image/jpeg;base64,${seen.picture}`}
              width={seen.width}
              height={seen.height}
              alt={t("picture", { computer: seen.computer ?? tc("computers.unnamed") })}
              className="mx-auto block h-auto max-h-[calc(90dvh-10rem)] w-auto max-w-full rounded-xl border border-line bg-surface-2"
            />
          </>
        ) : (
          (gone || sight.isPending) && (
            <p className="m-0 grid h-[min(24rem,50dvh)] place-items-center rounded-xl border border-line bg-surface-2 p-6 text-center text-sm text-muted">
              {t(gone ? "gone" : "waiting")}
            </p>
          )
        )}
        <p className="m-0 text-[11px] text-muted">{t("privacy")}</p>
      </div>
    </Modal>
  );
}
