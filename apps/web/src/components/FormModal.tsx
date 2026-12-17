"use client";

import { Modal, type ModalProps } from "@mantine/core";
import { useTranslations } from "next-intl";
import type { ReactNode } from "react";

/**
 * The second modal of a panel, opened by a button: forms are never on screen before someone asks
 * for them. Its content is mounted only while it is open, so a form always starts clean.
 */
export function FormModal({
  opened,
  onClose,
  title,
  size = "lg",
  children,
}: {
  opened: boolean;
  onClose: () => void;
  title: ReactNode;
  size?: ModalProps["size"];
  children: ReactNode;
}) {
  const t = useTranslations("common");
  return (
    <Modal
      opened={opened}
      onClose={onClose}
      title={title}
      size={size}
      centered
      closeButtonProps={{ "aria-label": t("close") }}
    >
      {children}
    </Modal>
  );
}
