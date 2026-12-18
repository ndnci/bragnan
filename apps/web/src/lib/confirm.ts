import type { ReactNode } from "react";
import { create } from "zustand";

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

export interface PendingConfirm extends ConfirmOptions {
  danger: boolean;
  resolve: (confirmed: boolean) => void;
}

/** The question being asked, if any: read by the one confirmation window (ConfirmHost). */
export const useConfirmStore = create<{ pending: PendingConfirm | null }>(() => ({ pending: null }));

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
    useConfirmStore.setState({ pending: { ...asked, danger: asked.danger ?? true, resolve } });
  });
}

/** Answers the question being asked, and closes the window. */
export function answerConfirm(confirmed: boolean) {
  useConfirmStore.getState().pending?.resolve(confirmed);
  useConfirmStore.setState({ pending: null });
}
