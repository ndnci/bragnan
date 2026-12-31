"use client";

import { Button, Loader } from "@mantine/core";
import { useTranslations } from "next-intl";
import { Alert } from "@/components/Alert";
import { Explained } from "@/components/Explain";
import { FormModal } from "@/components/FormModal";
import { Notice } from "@/components/Notice";
import { Terminal } from "@/components/Terminal";
import type { ScienceKit } from "@/lib/api";
import { busy } from "@/lib/kits";

/**
 * The installation of a kit, as it goes: what it writes, then how it ended. The server goes on by itself: the window
 * can be closed, and opened again from the kit.
 */
export function InstallKit({
  kit,
  opened,
  onClose,
  onRetry,
}: {
  kit: ScienceKit;
  opened: boolean;
  onClose: () => void;
  onRetry: () => void;
}) {
  const t = useTranslations("kits");
  const tc = useTranslations("common");
  const name = t(`names.${kit.id}`);
  const under = busy(kit);
  const failed = kit.state === "failed";
  return (
    <FormModal opened={opened} onClose={onClose} title={t("window.title", { name })} size="lg">
      <div className="flex flex-col gap-4 text-sm">
        {under && (
          <p className="m-0 flex items-center gap-2 font-medium" role="status">
            <Loader size={16} aria-hidden="true" />
            {t(`state.${kit.state as "waiting" | "installing"}`)}
          </p>
        )}
        {kit.state === "ready" && (
          <Notice tone="ok" role="status">
            {t("window.ready", { name })}
          </Notice>
        )}
        {failed && (
          <Alert color="red" title={t("state.failed")}>
            <span className="text-xs break-words whitespace-pre-wrap">{kit.error}</span>
          </Alert>
        )}
        {kit.said ? (
          <Terminal title={t("window.said")} text={kit.said} tall />
        ) : (
          under && <p className="m-0 text-xs text-muted">{t("window.soon")}</p>
        )}
        <div className="flex flex-wrap justify-end gap-2">
          {under ? (
            <Explained info={t("window.backgroundInfo")}>
              <Button variant="default" onClick={onClose}>
                {t("window.background")}
              </Button>
            </Explained>
          ) : (
            <Button variant={failed ? "default" : "filled"} onClick={onClose}>
              {tc("close")}
            </Button>
          )}
          {failed && <Button onClick={onRetry}>{t("retry")}</Button>}
        </div>
      </div>
    </FormModal>
  );
}
