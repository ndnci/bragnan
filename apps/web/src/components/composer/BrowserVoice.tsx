"use client";

import { Button, Modal } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useUi } from "@/lib/store";
import type { Voice } from "./useVoice";

/**
 * What the browser's own recognition does with what is said, before somebody dictates with it for the first
 * time. It used to stay under the field, on every request.
 */
export function BrowserVoice({ toRead }: { toRead: Voice["toRead"] }) {
  const t = useTranslations("composer.browserVoice");
  const privacy = useTranslations("voice")("systemPrivacy");
  const close = useTranslations("common")("close");
  const openSettings = useUi((s) => s.openSettings);
  return (
    <Modal
      opened={toRead !== null}
      onClose={() => toRead?.leave()}
      title={t("title")}
      centered
      radius="lg"
      closeButtonProps={{ "aria-label": close }}
    >
      {toRead && (
        <div className="flex flex-col gap-4" data-testid="browser-voice">
          <p className="m-0 text-sm">{privacy}</p>
          <p className="m-0 text-xs text-muted">{t("kept")}</p>
          <div className="flex flex-wrap justify-end gap-2">
            {toRead.server ? (
              <Button variant="default" onClick={() => toRead.goOn("local")}>
                {t("server")}
              </Button>
            ) : (
              <Button
                variant="default"
                onClick={() => {
                  toRead.leave();
                  openSettings("voice");
                }}
              >
                {t("other")}
              </Button>
            )}
            <Button data-autofocus onClick={() => toRead.goOn("system")}>
              {t("goOn")}
            </Button>
          </div>
        </div>
      )}
    </Modal>
  );
}
