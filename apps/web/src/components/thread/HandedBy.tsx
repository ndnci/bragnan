"use client";

import { Anchor } from "@mantine/core";
import { IconArrowForwardUp } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { OtherRequest } from "@bragnan/client/urgent";
import { openSubject } from "@/lib/store";

/** Above the words of a request that another one handed over (ADR-0173): the person did not write them. */
export function HandedBy({ by }: { by: OtherRequest | null }) {
  const t = useTranslations("together");
  if (!by) return null;
  return (
    <p className="handed-by over-sky">
      <IconArrowForwardUp size={14} className="request-flip shrink-0" aria-hidden="true" />
      <span className="min-w-0 [overflow-wrap:anywhere]">
        {by.request
          ? t.rich("handedBy", {
              request: by.request,
              link: (words) => (
                <Anchor
                  component="button"
                  type="button"
                  inherit
                  onClick={() => openSubject({ kind: "run", id: by.id })}
                >
                  {words}
                </Anchor>
              ),
            })
          : t("handedByUnnamed")}
      </span>
    </p>
  );
}
