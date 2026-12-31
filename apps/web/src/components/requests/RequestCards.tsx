"use client";

import "./requests.css";
import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { useReducedMotion } from "@mantine/hooks";
import { isOver, stateOf, stepOf, timeLeft, toneOf, type RequestCard } from "@bragnan/client/cards";
import { IconArrowRight, IconChevronDown, IconChevronUp, IconTrash, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { cardStages, usePutAway } from "@/lib/board";
import type { Private } from "@/lib/requestLimits";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { useNotify } from "../panels/ui";
import { PrivateIcon } from "../PrivateIcon";
import { useForgetPrivate } from "../useForgetPrivate";
import { useStageWords } from "../run/RunSteps";

/** The point that says where a request is at; its colour alone says nothing, its words do. */
export function StateDot({ card, label }: { card: Pick<RequestCard, "state">; label?: string }) {
  const t = useTranslations("cards.state");
  const words = label ?? t(stateOf(card));
  return (
    <Tooltip label={words}>
      <span className="request-dot" data-tone={toneOf(card)} role="img" aria-label={words} />
    </Tooltip>
  );
}

/** One topic: where its request is at, its title, the way to it, and its steps in miniature. */
function Card({ card, current, onOpen }: { card: RequestCard; current: boolean; onOpen: () => void }) {
  const t = useTranslations("cards");
  const secretly = useTranslations("private");
  const ago = useRelativeTime();
  const notify = useNotify();
  const words = useStageWords();
  const away = usePutAway();
  const forget = useForgetPrivate();
  const stages = useMemo(() => cardStages(card), [card]);
  const { at, count } = stepOf(stages);
  const step = stages[at - 1] && words(stages[at - 1]!).title;
  const state = t(`state.${stateOf(card)}`);
  const over = isOver(card);
  const secret = card.private;
  const how = secret && (secret.how as Private);
  const about = !over
    ? t("step", { at, count, title: step ?? "" })
    : secret
      ? t("private.gone", { time: ago(secret.deleted_at) })
      : ago(card.finished_at ?? card.created_at);
  return (
    <li
      className="request-card"
      data-testid="request-card"
      data-tone={toneOf(card)}
      data-state={stateOf(card)}
      data-private={how ?? undefined}
      style={secret ? ({ "--left": timeLeft(secret) } as CSSProperties) : undefined}
      aria-current={current || undefined}
    >
      <div className="flex items-center gap-2">
        <StateDot card={card} />
        {how && (
          <Tooltip label={secretly(`chip.${how}`)}>
            <span className="request-private" role="img" aria-label={secretly(`chip.${how}`)}>
              <PrivateIcon how={how} size={15} />
            </span>
          </Tooltip>
        )}
        <span className="min-w-0 flex-1 truncate text-[13px] font-medium" dir="auto">
          {card.title}
        </span>
        <Tooltip label={t("open")}>
          {/* Its click area is the whole card (requests.css). */}
          <ActionIcon
            className="request-open"
            variant="subtle"
            color="gray"
            size={24}
            radius="xl"
            aria-label={t("openLabel", { title: card.title, state })}
            data-does={t("open")}
            onClick={onOpen}
          >
            <IconArrowRight size={16} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      </div>
      <div className="mt-0.5 flex min-h-5 items-center gap-2">
        <p className="m-0 min-w-0 flex-1 truncate text-[11px] text-muted">
          {about}
          {card.requests > 1 && ` · ${t("count", { count: card.requests })}`}
        </p>
        {over && secret && (
          <Tooltip label={secretly("deleteNow")}>
            <ActionIcon
              className="request-away"
              variant="subtle"
              color="red"
              size={20}
              radius="xl"
              aria-label={`${secretly("deleteNow")}: ${card.title}`}
              data-does={secretly("deleteNow")}
              onClick={() => void forget(card.conversation_id)}
            >
              <IconTrash size={13} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        )}
        {over && !secret && (
          <Tooltip label={t("putAwayAbout")} multiline maw={240}>
            <ActionIcon
              className="request-away"
              variant="subtle"
              color="gray"
              size={20}
              radius="xl"
              aria-label={t("putAway", { title: card.title })}
              data-info={t("putAwayAbout")}
              onClick={() => away.mutate(card.id, { onError: notify.error })}
            >
              <IconX size={13} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        )}
      </div>
      <div
        className="request-steps"
        role="img"
        aria-label={t("step", { at, count, title: step ?? "" })}
        data-testid="request-steps"
      >
        {stages.map((s) => (
          <span key={s.id} data-state={s.state} />
        ))}
      </div>
    </li>
  );
}

/** Shows a card's request under the sphere; the next message goes on with its topic. */
export function useOpenCard() {
  const openCard = useUi((s) => s.openCard);
  return (card: RequestCard) => openCard(card);
}

/**
 * The cards on top of each other, the latest first: as many as fit, the others a turn away, above
 * and below.
 */
export function CardStack({
  cards,
  current,
  onOpen,
  onEnd,
}: {
  cards: readonly RequestCard[];
  /** The card of the request on screen. */
  current: string | null;
  onOpen: (card: RequestCard) => void;
  /** The end of the list is near, and there are more cards to ask for. */
  onEnd?: () => void;
}) {
  const t = useTranslations("cards");
  const still = useReducedMotion();
  const list = useRef<HTMLUListElement>(null);
  const [hidden, setHidden] = useState({ above: 0, below: 0 });

  useEffect(() => {
    const el = list.current;
    if (!el) return;
    const look = () => {
      const view = el.getBoundingClientRect();
      let above = 0;
      let below = 0;
      for (const item of el.children) {
        const { top, bottom } = item.getBoundingClientRect();
        const middle = (top + bottom) / 2;
        if (middle < view.top) above++;
        else if (middle > view.bottom) below++;
      }
      setHidden((h) => (h.above === above && h.below === below ? h : { above, below }));
    };
    look();
    const sizes = new ResizeObserver(look);
    sizes.observe(el);
    el.addEventListener("scroll", look, { passive: true });
    return () => {
      sizes.disconnect();
      el.removeEventListener("scroll", look);
    };
  }, [cards.length]);

  const near = useRef(onEnd);
  useEffect(() => {
    near.current = onEnd;
  });
  const more = !!onEnd;
  useEffect(() => {
    const end = list.current?.lastElementChild;
    if (!more || !end) return;
    const seen = new IntersectionObserver(([e]) => e?.isIntersecting && near.current?.(), {
      root: list.current,
      rootMargin: "200px",
    });
    seen.observe(end);
    return () => seen.disconnect();
  }, [more, cards.length]);

  // A request just asked is never left out of sight above.
  const latest = cards[0]?.id;
  useEffect(() => {
    list.current?.scrollTo({ top: 0, behavior: "instant" });
  }, [latest]);

  const turn = (way: 1 | -1) => {
    const el = list.current;
    el?.scrollBy({ top: way * el.clientHeight * 0.9, behavior: still ? "instant" : "smooth" });
  };

  return (
    <div className="request-stack">
      {hidden.above > 0 && (
        <Button
          variant="subtle"
          color="gray"
          size="compact-xs"
          leftSection={<IconChevronUp size={14} aria-hidden="true" />}
          onClick={() => turn(-1)}
        >
          {t("above", { count: hidden.above })}
        </Button>
      )}
      <ul ref={list} aria-label={t("title")}>
        {cards.map((card) => (
          <Card key={card.id} card={card} current={card.id === current} onOpen={() => onOpen(card)} />
        ))}
      </ul>
      {hidden.below > 0 && (
        <Button
          variant="subtle"
          color="gray"
          size="compact-xs"
          leftSection={<IconChevronDown size={14} aria-hidden="true" />}
          onClick={() => turn(1)}
        >
          {t("below", { count: hidden.below })}
        </Button>
      )}
    </div>
  );
}

/** Says aloud, to people who do not see the cards, what changed on them. */
export function CardNews({ cards }: { cards: readonly RequestCard[] }) {
  const t = useTranslations("cards.news");
  return (
    <span className="sr-only" role="status">
      {cards
        .map((c) => {
          const state = stateOf(c);
          return state === "unread" || state === "waiting" || state === "blocked"
            ? t(state, { title: c.title })
            : "";
        })
        .join(" ")}
    </span>
  );
}
