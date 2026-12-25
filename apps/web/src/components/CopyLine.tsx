"use client";

import { Button, CopyButton } from "@mantine/core";
import { IconCheck, IconCopy } from "@tabler/icons-react";
import { useTranslations } from "next-intl";

/** An address to give, and the button that copies it. */
export function CopyLine({ text, label }: { text: string; label: string }) {
  const t = useTranslations("files.links");
  return (
    <div className="flex items-center gap-2">
      <code
        dir="ltr"
        className="min-w-0 flex-1 break-all rounded-lg border border-line bg-surface px-2 py-1 text-xs"
        aria-label={label}
      >
        {text}
      </code>
      <CopyButton value={text}>
        {({ copied, copy }) => (
          <Button
            size="compact-sm"
            variant="default"
            onClick={copy}
            leftSection={
              copied ? <IconCheck size={14} aria-hidden="true" /> : <IconCopy size={14} aria-hidden="true" />
            }
          >
            {copied ? t("copied") : t("copy")}
          </Button>
        )}
      </CopyButton>
    </div>
  );
}
