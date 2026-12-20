"use client";

import { Button, Modal, type ModalProps } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useEffect, useRef, type ReactNode } from "react";
import { create } from "zustand";

const useOpenForms = create<{ count: number }>(() => ({ count: 0 }));

/** The windows open over the panels, the last one opened on top. */
const layers: { escape: () => void }[] = [];
/** The presses of Escape that were for a window of `layers`, decided before anyone heard them. */
const forLayers = new WeakSet<KeyboardEvent>();

/**
 * Before any window hears the key: whether it is for the top one. Not when a list or a menu inside
 * it closes with it, as Mantine's own windows decide.
 */
function decide(event: KeyboardEvent) {
  if (event.key !== "Escape" || event.isComposing || layers.length === 0) return;
  const target = event.target as HTMLElement | null;
  if (target?.getAttribute?.("data-mantine-stop-propagation") === "true") return;
  const layer = event
    .composedPath()
    .find(
      (t): t is Element =>
        t instanceof Element && t.matches('[data-mantine-escape-popover], [aria-modal="true"]'),
    );
  if (layer?.hasAttribute("data-mantine-escape-popover")) return;
  forLayers.add(event);
}

/**
 * After every window heard the key, the top one closes. The panels heard it while it was still
 * open, and left it alone: closing it then, never earlier, keeps the panel behind it open.
 */
function close(event: KeyboardEvent) {
  if (!forLayers.has(event) || event.defaultPrevented) return;
  layers.at(-1)?.escape();
}

/**
 * Whether a form is open over the panel. The panel then leaves Escape to the form: both listen to
 * the same key, and closing the form must not close the panel behind it.
 */
export function useFormOpen() {
  return useOpenForms((s) => s.count > 0);
}

/**
 * A modal over a panel takes Escape for itself while it is open, so that closing it does not close
 * the panel behind it. Escape then calls `escape` when it is on top, never what is under it; the
 * modal gives Mantine `closeOnEscape={false}`. Without `escape`, Escape does nothing while it is open.
 */
export function useHoldsEscape(opened: boolean, escape?: () => void) {
  const latest = useRef(escape);
  useEffect(() => {
    latest.current = escape;
  });
  useEffect(() => {
    if (!opened) return;
    const layer = { escape: () => latest.current?.() };
    if (layers.length === 0) {
      window.addEventListener("keydown", decide, { capture: true });
      window.addEventListener("keydown", close);
    }
    layers.push(layer);
    useOpenForms.setState((s) => ({ count: s.count + 1 }));
    return () => {
      layers.splice(layers.indexOf(layer), 1);
      if (layers.length === 0) {
        window.removeEventListener("keydown", decide, { capture: true });
        window.removeEventListener("keydown", close);
      }
      useOpenForms.setState((s) => ({ count: s.count - 1 }));
    };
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
  useHoldsEscape(opened, guarded ? undefined : onClose);
  return (
    <Modal
      opened={opened}
      onClose={onClose}
      title={title}
      size={size}
      centered
      closeOnClickOutside={!guarded}
      closeOnEscape={false}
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
