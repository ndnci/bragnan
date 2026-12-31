"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { IconArrowsMaximize, IconArrowsMinimize, IconTerminal2 } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { type ReactNode, useLayoutEffect, useRef } from "react";

/** The same in light and dark, as programs choose their colours for a dark screen. */
export const COLOURS = {
  background: "#10141b",
  foreground: "#e6e9ef",
  cursor: "#e6e9ef",
  cursorAccent: "#10141b",
  selectionBackground: "#3b4a66",
};

/** How large it is, kept from the line that asks for the code to the shell that follows. */
export interface Size {
  /** It takes the height there is: in a widget. */
  fill?: boolean;
  /** The whole window. */
  full: boolean;
  onFull: (full: boolean) => void;
}

/** The window of a terminal of the server: the same before, while and after a shell runs in it (ADR-0284). */
export function TerminalFrame({
  size: { fill, full, onFull },
  actions,
  below,
  children,
}: {
  size: Size;
  actions?: ReactNode;
  below?: ReactNode;
  /** The dark surface. */
  children: (className: string) => ReactNode;
}) {
  const t = useTranslations("serverTerminal");
  const box = useRef<HTMLElement>(null);

  // Above everything, whatever window or widget it is in.
  useLayoutEffect(() => {
    const el = box.current;
    if (!full || !el?.showPopover) return;
    el.setAttribute("popover", "manual");
    el.showPopover();
    return () => {
      if (el.isConnected) el.hidePopover();
      el.removeAttribute("popover");
    };
  }, [full]);

  return (
    <figure
      ref={box}
      data-testid="server-terminal"
      className={
        full
          ? "fixed inset-0 m-0 flex h-dvh max-h-none w-dvw max-w-none flex-col gap-2 border-0 bg-bg p-3 text-ink"
          : `m-0 flex flex-col gap-2 ${fill ? "h-full min-h-[220px]" : ""}`
      }
    >
      <figcaption className="flex flex-wrap items-center justify-end gap-2 text-sm">
        {/* What is around says its name, unless it takes the whole window. */}
        {full && <IconTerminal2 size={16} className="shrink-0 text-muted" aria-hidden="true" />}
        <span className={full ? "min-w-0 flex-1 truncate font-medium" : "sr-only"}>{t("screen")}</span>
        {actions}
        <Tooltip label={t(full ? "smaller" : "larger")}>
          <ActionIcon
            variant="subtle"
            aria-label={t(full ? "smaller" : "larger")}
            onClick={() => onFull(!full)}
          >
            {full ? (
              <IconArrowsMinimize size={16} aria-hidden="true" />
            ) : (
              <IconArrowsMaximize size={16} aria-hidden="true" />
            )}
          </ActionIcon>
        </Tooltip>
      </figcaption>
      {children(
        `relative overflow-hidden rounded-xl border border-line p-2 ${full || fill ? "min-h-0 flex-1" : "h-[clamp(240px,calc(100dvh-420px),520px)]"}`,
      )}
      {below}
    </figure>
  );
}
