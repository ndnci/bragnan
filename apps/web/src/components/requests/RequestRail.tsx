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
function useNew(): () => void {
  const go = useUi((s) => s.go);
  const holdTopic = useUi((s) => s.holdTopic);
  return () => {
    holdTopic(null);
    go(HOME);
    document.querySelector<HTMLTextAreaElement>("[data-guide=composer] textarea")?.focus();
  };
}

/** The same with its name: at the top of the requests beside the sphere, or above the message box without them. */
export function NewConversation() {
  const t = useTranslations("cards");
  const start = useNew();
  return (
    <button
      type="button"
      className="request-pill"
      data-kind="new"
      data-testid="new-conversation"
      onClick={start}
    >
      <IconMessagePlus size={16} stroke={1.8} aria-hidden="true" />
      {t("new")}
    </button>
  );
}

/** The same, where there is no room for its name. */
export function NewRequest({ onDone }: { onDone?: () => void }) {
  const t = useTranslations("cards");
  const start = useNew();
  return (
    <Tooltip label={t("new")}>
      <ActionIcon
        variant="subtle"
        color="gray"
        size={28}
        aria-label={t("new")}
        onClick={() => {
          onDone?.();
          start();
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

/** Whether there are requests to list. With only private ones, all hidden, the way to see them again stays. */
export function useRequestsThere(): boolean {
  const { cards } = useCardsDown();
  const kept = usePrivateRequests().data;
  return cards.length > 0 || (!!kept?.listed && kept.conversations.length > 0);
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
  if (!useRequestsThere()) return null;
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
      <div className={`over-sky mx-0.5 flex items-center gap-1 ${open ? "" : "flex-col"}`}>
        {open && <h2 className="m-0 flex-1 text-xs font-medium text-muted">{t("title")}</h2>}
        <PrivateAmongCards />
        <AllRequests />
        {!open && <NewRequest />}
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
      {open && <NewConversation />}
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
