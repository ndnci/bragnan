"use client";

import { ActionIcon, CopyButton, Tooltip } from "@mantine/core";
import { IconCheck, IconCopy } from "@tabler/icons-react";
import { useTranslations } from "next-intl";

/** Copies a value written beside it. */
export function CopyIcon({ value }: { value: string }) {
  const t = useTranslations("common");
  return (
    <CopyButton value={value}>
      {({ copied, copy }) => (
        <Tooltip label={t(copied ? "copied" : "copy")}>
          <ActionIcon size="sm" variant="subtle" onClick={copy} aria-label={t("copy")}>
            {copied ? <IconCheck size={14} aria-hidden="true" /> : <IconCopy size={14} aria-hidden="true" />}
          </ActionIcon>
        </Tooltip>
      )}
    </CopyButton>
  );
}

/** A command (or a line of a file) to use on the server: whole, never cut, with a button to copy it. */
export function Command({ children }: { children: string }) {
  return (
    <span className="flex w-fit max-w-full items-center gap-1 rounded-md bg-surface py-0.5 ps-2 pe-1 text-text">
      <code className="min-w-0 font-mono text-xs [overflow-wrap:anywhere]">{children}</code>
      <CopyIcon value={children} />
    </span>
  );
}
