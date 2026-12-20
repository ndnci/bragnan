"use client";

import { Button, Modal } from "@mantine/core";
import { useTranslations } from "next-intl";
import { answerConfirm, useConfirmStore } from "@/lib/confirm";
import { useHoldsEscape } from "./FormModal";

export { confirmAction, type ConfirmOptions } from "@/lib/confirm";

/** The one confirmation window of the app, mounted once in the providers. */
export function ConfirmHost() {
  const t = useTranslations("common");
  const pending = useConfirmStore((s) => s.pending);
  useHoldsEscape(!!pending, () => answerConfirm(false));
  return (
    <Modal
      opened={!!pending}
      onClose={() => answerConfirm(false)}
      title={pending?.title ?? t("confirmTitle")}
      size="sm"
      centered
      closeOnEscape={false}
      // Above the forms and panels it is asked from.
      zIndex={400}
      closeButtonProps={{ "aria-label": t("close") }}
    >
      {pending && (
        <div className="flex flex-col gap-4">
          <div className="m-0 text-sm">{pending.message}</div>
          <div className="flex flex-wrap justify-end gap-2">
            <Button variant="default" onClick={() => answerConfirm(false)}>
              {t("cancel")}
            </Button>
            <Button
              color={pending.danger ? "red" : "accent"}
              data-autofocus
              onClick={() => answerConfirm(true)}
            >
              {pending.confirmLabel ?? t("confirm")}
            </Button>
          </div>
        </div>
      )}
    </Modal>
  );
}
