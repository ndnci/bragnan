"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { stateOf, toneOf } from "@bragnan/client/cards";
import {
  IconLayoutSidebarLeftCollapse,
  IconLayoutSidebarLeftExpand,
  IconListDetails,
  IconMessagePlus,
  IconSearch,
  IconSpy,
  IconSpyOff,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCardsDown } from "@/lib/board";
import { usePrivateRequests } from "@/lib/api";
import { useCardsOpen, useCardsPrivate } from "@/lib/preferences";
import { HOME } from "@/lib/routes";
import { useUi } from "@/lib/store";
import { CardStack, useOpenCard } from "./RequestCards";

/** Starts on something else: the sphere alone, its next message filed by the agent. */
export function NewRequest({ onDone }: { onDone?: () => void }) {
  const t = useTranslations("cards");
  const go = useUi((s) => s.go);
  const holdTopic = useUi((s) => s.holdTopic);
  return (
    <Tooltip label={t("new")}>
      <ActionIcon
        variant="subtle"
        color="gray"
        size={28}
        aria-label={t("new")}
        onClick={() => {
          holdTopic(null);
          go(HOME);
          onDone?.();
          document.querySelector<HTMLTextAreaElement>("[data-guide=composer] textarea")?.focus();
        }}
      >
        <IconMessagePlus size={17} stroke={1.6} aria-hidden="true" />
      </ActionIcon>
    </Tooltip>
  );
}

/** The ways to every request, whatever the cards show (ADR-0119): looking for one, and all of them. */
export function AllRequests({ onDone }: { onDone?: () => void }) {
  const t = useTranslations("cards");
  const go = useUi((s) => s.go);
  return (
    <>
      {(["search", "all"] as const).map((way) => {
        const Icon = way === "search" ? IconSearch : IconListDetails;
        return (
          <Tooltip key={way} label={t(way)}>
            <ActionIcon
              variant="subtle"
              color="gray"
              size={28}
              aria-label={t(way)}
              data-tour={way === "all" ? "window" : undefined}
              onClick={() => {
                onDone?.();
                go({ panel: "requests", ...(way === "search" && { view: "search" }) });
              }}
            >
              <Icon size={17} stroke={1.6} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        );
      })}
    </>
  );
}

/**
 * Shows or hides the private conversations among the cards. There while there is one, and administrators let
 * them be seen.
 */
export function PrivateAmongCards() {
  const t = useTranslations("cards.private");
  const [shown, setShown] = useCardsPrivate();
  const kept = usePrivateRequests().data;
  if (!kept?.listed || kept.conversations.length === 0) return null;
  const label = t(shown ? "hide" : "show");
  const Icon = shown ? IconSpy : IconSpyOff;
  return (
    <Tooltip label={label}>
      <ActionIcon
        variant="subtle"
        color={shown ? "accent" : "gray"}
        size={28}
        aria-label={label}
        aria-pressed={shown}
        onClick={() => setShown(!shown)}
      >
        <Icon size={17} stroke={1.6} aria-hidden="true" />
      </ActionIcon>
    </Tooltip>
  );
}

/**
 * The requests beside the sphere, one card per topic (ADR-0094): everything at work, what waits
 * for the person and what just ended, one click away. Folded, only their points stay.
 */
export function RequestRail({ current }: { current: string | null }) {
  const t = useTranslations("cards");
  const { cards, more, next } = useCardsDown();
  const [open, setOpen] = useCardsOpen();
  const menuOpen = useUi((s) => s.menuOpen);
  const show = useOpenCard();
  const kept = usePrivateRequests().data;
  // With only private ones, all hidden, the way to see them again stays.
  if (cards.length === 0 && !(kept?.listed && kept.conversations.length > 0)) return null;
  const Fold = open ? IconLayoutSidebarLeftCollapse : IconLayoutSidebarLeftExpand;
  const fold = t(open ? "fold" : "unfold");
  return (
    <nav
      className="request-rail"
      aria-label={t("title")}
      data-testid="request-rail"
      data-folded={!open || undefined}
      // The open menu may reach this far.
      data-behind={menuOpen || undefined}
      inert={menuOpen}
    >
      <div className={`flex items-center gap-1 ${open ? "ps-1.5" : "flex-col"}`}>
        {open && <h2 className="m-0 flex-1 text-xs font-medium text-muted">{t("title")}</h2>}
        <PrivateAmongCards />
        <AllRequests />
        <NewRequest />
        <Tooltip label={fold}>
          <ActionIcon
            variant="subtle"
            color="gray"
            size={28}
            aria-label={fold}
            aria-expanded={open}
            onClick={() => setOpen(!open)}
          >
            <Fold size={17} stroke={1.6} className="request-flip" aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      </div>
      {open ? (
        <CardStack cards={cards} current={current} onOpen={show} onEnd={more ? next : undefined} />
      ) : (
        <ul className="request-points" aria-label={t("title")}>
          {cards.map((card) => {
            const label = t("openLabel", { title: card.title, state: t(`state.${stateOf(card)}`) });
            return (
              <li key={card.id} aria-current={card.id === current || undefined}>
                <Tooltip label={label} position="right" multiline maw={280}>
                  <button type="button" aria-label={label} onClick={() => show(card)}>
                    <span
                      className="request-dot"
                      data-tone={toneOf(card)}
                      data-private={card.private ? "" : undefined}
                    />
                  </button>
                </Tooltip>
              </li>
            );
          })}
        </ul>
      )}
    </nav>
  );
}
