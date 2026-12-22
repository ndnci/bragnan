"use client";

import type { DocumentView } from "@bragnan/client/views";
import { Button } from "@mantine/core";
import { IconFileTypePdf } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useRef } from "react";
import { printed } from "@/lib/print";
import { Frame, Line, Prose } from "./parts";

/**
 * A page to keep: an invoice, a quote, a list. White like paper in both themes, it follows the
 * quantities and the values of the answer, and is saved as it is at that moment.
 */
export function DocumentOf({ title, text }: DocumentView) {
  const t = useTranslations("views");
  const page = useRef<HTMLElement>(null);
  return (
    <Frame
      title={title}
      bare
      actions={
        <Button
          size="compact-sm"
          variant="light"
          leftSection={<IconFileTypePdf size={15} aria-hidden="true" />}
          onClick={() => page.current && printed(page.current, title)}
        >
          {t("savePdf")}
        </Button>
      }
    >
      <article ref={page} className="view-page" data-mantine-color-scheme="light">
        <h1>
          <Line>{title}</Line>
        </h1>
        <Prose>{text}</Prose>
      </article>
    </Frame>
  );
}
