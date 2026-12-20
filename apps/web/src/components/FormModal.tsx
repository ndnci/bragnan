"use client";

import { Button, Modal, type ModalProps } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useEffect, type ReactNode } from "react";
import { create } from "zustand";

const useOpenForms = create<{ count: number }>(() => ({ count: 0 }));

/**
 * Whether a form is open over the panel. The panel then leaves Escape to the form: both listen to
 * the same key, and closing the form must not close the panel behind it.
 */
export function useFormOpen() {
  return useOpenForms((s) => s.count > 0);
}

/**
 * A modal over a panel takes Escape for itself while it is open, so that closing it does not close
 * the panel behind it.
 */
export function useHoldsEscape(opened: boolean) {
  useEffect(() => {
    if (!opened) return;
    useOpenForms.setState((s) => ({ count: s.count + 1 }));
    // Given back once the key has been heard by every window: the panel may hear it after this one
    // closed, and would take it for itself.
    return () => void setTimeout(() => useOpenForms.setState((s) => ({ count: s.count - 1 })));
  }, [opened]);
}

/**
 * The second modal of a panel, opened by a button: forms are never on screen before someone asks
 * for them. Its content is mounted only while it is open, so a form always starts clean.
 */
export function FormModal({
  opened,
  onClose,
  title,
  size = "lg",
  guarded = false,
  children,
}: {
  opened: boolean;
  onClose: () => void;
  title: ReactNode;
  size?: ModalProps["size"];
  /** It shows something only once (a token, a link): only its buttons close it, not a stray click. */
  guarded?: boolean;
  children: ReactNode;
}) {
  const t = useTranslations("common");
  useHoldsEscape(opened);
  return (
    <Modal
      opened={opened}
      onClose={onClose}
      title={title}
      size={size}
      centered
      closeOnClickOutside={!guarded}
      closeOnEscape={!guarded}
      closeButtonProps={{ "aria-label": t("close") }}
    >
      {children}
    </Modal>
  );
}

/** The last row of a form in a `FormModal`: Cancel, then what the form does (its submit button). */
export function FormActions({ onCancel, children }: { onCancel: () => void; children: ReactNode }) {
  const t = useTranslations("common");
  return (
    <div className="flex flex-wrap justify-end gap-2">
      <Button variant="default" onClick={onCancel}>
        {t("cancel")}
      </Button>
      {children}
    </div>
  );
}
