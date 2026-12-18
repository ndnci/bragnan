"use client";

import { Button, Modal } from "@mantine/core";
import { useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { create } from "zustand";
import { useHoldsEscape } from "./FormModal";

export interface ConfirmOptions {
  /** What is asked, as a sentence ("Delete the rule “Invoices”?"). */
  message: ReactNode;
  /** The title of the window; "Are you sure?" when left out. */
  title?: ReactNode;
  /** The confirming button's text, naming the action ("Delete"); "Confirm" when left out. */
  confirmLabel?: ReactNode;
  /** A red confirming button, for what cannot be undone. True when left out. */
  danger?: boolean;
}

interface Pending extends ConfirmOptions {
  resolve: (confirmed: boolean) => void;
}

const useConfirmStore = create<{ pending: Pending | null }>(() => ({ pending: null }));

/**
 * Asks before an action, in Bragnan's own window: never the browser's `confirm()`, which cannot be
 * styled, translated in its buttons, or read the same way on every device. Resolves to true when
 * the person confirms, false when they cancel or close the window. A second question replaces the
 * first, which then resolves to false.
 */
export function confirmAction(options: ConfirmOptions | string): Promise<boolean> {
  const asked = typeof options === "string" ? { message: options } : options;
  return new Promise((resolve) => {
    useConfirmStore.getState().pending?.resolve(false);
    useConfirmStore.setState({ pending: { danger: true, ...asked, resolve } });
  });
}

/** The one confirmation window of the app, mounted once in the providers. */
export function ConfirmHost() {
  const t = useTranslations("common");
  const pending = useConfirmStore((s) => s.pending);
  useHoldsEscape(!!pending);
  const answer = (confirmed: boolean) => {
    pending?.resolve(confirmed);
    useConfirmStore.setState({ pending: null });
  };
  return (
    <Modal
      opened={!!pending}
      onClose={() => answer(false)}
      title={pending?.title ?? t("confirmTitle")}
      size="sm"
      centered
      // Above the forms and panels it is asked from.
      zIndex={400}
      closeButtonProps={{ "aria-label": t("close") }}
    >
      {pending && (
        <div className="flex flex-col gap-4">
          <div className="m-0 text-sm">{pending.message}</div>
          <div className="flex flex-wrap justify-end gap-2">
            <Button variant="default" onClick={() => answer(false)}>
              {t("cancel")}
            </Button>
            <Button color={pending.danger ? "red" : "accent"} data-autofocus onClick={() => answer(true)}>
              {pending.confirmLabel ?? t("confirm")}
            </Button>
          </div>
        </div>
      )}
    </Modal>
  );
}
