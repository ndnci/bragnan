"use client";

import { Drawer } from "@mantine/core";
import { toneOf } from "@bragnan/client/cards";
import { IconChevronUp } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { usePrivateRequests } from "@/lib/api";
import { useCardsDown } from "@/lib/board";
import { CardStack, useOpenCard } from "./RequestCards";
import { AllRequests, NewRequest, PrivateAmongCards } from "./RequestRail";

/** Points shown on the pill; the number beside them counts every card. */
const POINTS = 5;

/**
 * The cards where there is no room beside the sphere: a pill above the composer with their points,
 * which opens them from the bottom of the screen.
 */
export function RequestPill({ current }: { current: string | null }) {
  const t = useTranslations("cards");
  const { cards, more, next } = useCardsDown();
  const [open, setOpen] = useState(false);
  const show = useOpenCard();
  const kept = usePrivateRequests().data;
  if (cards.length === 0 && !(kept?.listed && kept.conversations.length > 0)) return null;
  return (
    <>
      <button
        type="button"
        className="request-pill"
        data-testid="request-pill"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen(true)}
      >
        <span className="flex gap-1" aria-hidden="true">
          {cards.slice(0, POINTS).map((c) => (
            <span key={c.id} className="request-dot" data-tone={toneOf(c)} />
          ))}
        </span>
        {t("topics", { count: cards.length })}
        <IconChevronUp size={14} aria-hidden="true" />
      </button>
      <Drawer
        opened={open}
        onClose={() => setOpen(false)}
        position="bottom"
        size="auto"
        radius="lg"
        closeButtonProps={{ "aria-label": t("close") }}
        title={
          <span className="flex items-center gap-2 text-[15px] font-semibold">
            {t("title")}
            <PrivateAmongCards />
            <AllRequests onDone={() => setOpen(false)} />
            <NewRequest onDone={() => setOpen(false)} />
          </span>
        }
        classNames={{ content: "request-sheet" }}
      >
        <CardStack
          cards={cards}
          current={current}
          onEnd={more ? next : undefined}
          onOpen={(card) => {
            setOpen(false);
            show(card);
          }}
        />
      </Drawer>
    </>
  );
}
