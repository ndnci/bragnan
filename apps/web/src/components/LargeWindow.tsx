"use client";

import "./LargeWindow.css";
import { Modal, Tooltip, UnstyledButton } from "@mantine/core";
import { useMediaQuery } from "@mantine/hooks";
import { IconArrowsMaximize, IconArrowsMinimize, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { PHONE } from "@/lib/screen";
import { setWideWindows, useWideWindows } from "@/lib/wideWindows";

/**
 * The frame of the large windows (the panels, all details, the helpers): one size whatever they show, and
 * above it a bar of its own, darker, whose two dots take the whole screen and close. On a phone they always
 * take the whole screen.
 */
export function LargeWindow({
  opened,
  onClose,
  title,
  size = 980,
  closeOnEscape,
  trapFocus,
  children,
}: {
  opened: boolean;
  onClose: () => void;
  title: React.ReactNode;
  size?: number;
  closeOnEscape?: boolean;
  trapFocus?: boolean;
  children: React.ReactNode;
}) {
  const phone = useMediaQuery(PHONE, false, { getInitialValueInEffect: false });
  const wide = useWideWindows();
  return (
    <Modal.Root
      opened={opened}
      onClose={onClose}
      closeOnEscape={closeOnEscape}
      trapFocus={trapFocus}
      size={size}
      fullScreen={phone || wide}
      className="panel-modal"
      centered
    >
      <Modal.Overlay color="var(--veil)" backgroundOpacity={0.55} blur={8} />
      <Modal.Content radius={16}>
        <WindowBar wide={wide} resizable={!phone} onClose={onClose} />
        {title && (
          <Modal.Header>
            <Modal.Title>{title}</Modal.Title>
          </Modal.Header>
        )}
        <Modal.Body>{children}</Modal.Body>
      </Modal.Content>
    </Modal.Root>
  );
}

function WindowBar({ wide, resizable, onClose }: { wide: boolean; resizable: boolean; onClose: () => void }) {
  const t = useTranslations();
  const size = t(wide ? "answer.smaller" : "answer.fullScreen");
  const Size = wide ? IconArrowsMinimize : IconArrowsMaximize;
  return (
    <div
      className="window-bar"
      // As on a computer; the button does the same for the keyboard.
      onDoubleClick={(e) => resizable && e.target === e.currentTarget && setWideWindows(!wide)}
    >
      {resizable && (
        <Tooltip label={size}>
          <UnstyledButton
            className="window-dot"
            data-dot="size"
            aria-label={size}
            onClick={() => setWideWindows(!wide)}
          >
            <span>
              <Size size={12} stroke={2.4} aria-hidden="true" />
            </span>
          </UnstyledButton>
        </Tooltip>
      )}
      <Tooltip label={t("common.close")}>
        <UnstyledButton
          className="window-dot"
          data-dot="close"
          aria-label={t("common.close")}
          // Else the badge beside the name takes the focus, and its explanation covers the tabs.
          data-autofocus
          onClick={onClose}
        >
          <span>
            <IconX size={13} stroke={2.6} aria-hidden="true" />
          </span>
        </UnstyledButton>
      </Tooltip>
    </div>
  );
}
