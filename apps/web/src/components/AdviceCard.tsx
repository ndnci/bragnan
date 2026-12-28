"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { IconX, type Icon } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useRef, type ReactNode } from "react";
import { useClosedNotes } from "@/lib/closedNotes";

/** Something Bragnan proposes, with the one button that does it (ADR-0230). `note`: its name among those that are closed. */
export function AdviceCard({
  note,
  sign: Sign,
  action,
  about,
  busy,
  onGo,
  testid,
  reveal = false,
  className = "",
  children,
}: {
  note: string;
  sign: Icon;
  action: string;
  /** What pressing means, under the button. */
  about?: string;
  busy: boolean;
  onGo: () => void;
  testid: string;
  /** On a small screen it may begin under the fold: it is brought in sight, once. */
  reveal?: boolean;
  className?: string;
  children: ReactNode;
}) {
  const t = useTranslations("advice");
  const tc = useTranslations("common");
  const closed = useClosedNotes((s) => s.closed.includes(note));
  const close = useClosedNotes((s) => s.close);
  const card = useRef<HTMLElement>(null);
  useEffect(() => {
    if (reveal) card.current?.scrollIntoView({ block: "nearest" });
  }, [reveal]);
  if (closed) return null;
  return (
    <aside
      ref={card}
      aria-label={t("title")}
      className={`grid scroll-mb-10 grid-cols-[auto_minmax(0,1fr)_auto] gap-x-3 gap-y-2 rounded-2xl border border-line bg-surface px-4 py-3 text-start ${className}`}
      data-testid={testid}
    >
      <Sign size={18} stroke={1.7} className="mt-0.5 text-accent" aria-hidden="true" />
      <p className="m-0 text-sm text-ink">{children}</p>
      <Tooltip label={tc("close")}>
        <ActionIcon
          size="sm"
          variant="subtle"
          color="gray"
          aria-label={tc("close")}
          onClick={() => close(note)}
        >
          <IconX size={14} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
      {/* Under the words, and as wide as the card: the longest languages have two lines on a phone. */}
      <div className="col-span-2 col-start-2 flex flex-col items-start gap-1.5">
        <Button
          size="compact-sm"
          variant="light"
          loading={busy}
          onClick={onGo}
          classNames={{
            root: "h-auto! min-h-7! max-w-full py-1!",
            label: "overflow-visible! text-start leading-snug whitespace-normal!",
          }}
        >
          {action}
        </Button>
        {about && <small className="text-xs text-muted">{about}</small>}
      </div>
    </aside>
  );
}
