"use client";

import "./links.css";
import { HoverCard } from "@mantine/core";
import { useIntersection } from "@mantine/hooks";
import type { LinkCard } from "@bragnan/client/links";
import { siteOf } from "@bragnan/client/views";
import { IconExternalLink, IconWorld } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useContext, useState, type ReactNode } from "react";
import { type LinkPreview, useLinkPreview, useLinkPreviews, useMe } from "@/lib/api";
import { webPicture } from "../pictures/Picture";
import { Words } from "../Markdown";
import { useAnswer } from "./context";
import { Outside } from "./outside";

/** A request of the server; the pages of apps have a name of their own, and nothing was searched for them. */
const REQUEST = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;

/**
 * The request whose links may be looked at, null where they stay plain links: the server reads the pages for those
 * who have an account, once the answer is whole (ADR-0235).
 */
export function usePreviewed(): string | null {
  const outside = useContext(Outside);
  const { id, written } = useAnswer();
  return !outside && written && REQUEST.test(id) ? id : null;
}

export function useShowsPreviews(): boolean {
  return useMe().data?.features?.includes("link_previews") ?? false;
}

/** The icon of a site, or a globe: the server fetched it, never this browser. */
export function SiteIcon({ run, icon, size = 16 }: { run: string; icon?: string | null; size?: number }) {
  const [gone, setGone] = useState(false);
  if (!icon || gone)
    return <IconWorld size={size} stroke={1.7} className="shrink-0 text-muted" aria-hidden="true" />;
  return (
    // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
    <img
      src={webPicture(run, icon)}
      alt=""
      width={size}
      height={size}
      loading="lazy"
      decoding="async"
      className="link-icon"
      onError={() => setGone(true)}
    />
  );
}

function PagePicture({ run, picture, onGone }: { run: string; picture: string; onGone: () => void }) {
  return (
    // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
    <img src={webPicture(run, picture)} alt="" loading="lazy" decoding="async" onError={onGone} />
  );
}

/**
 * A link among the words. When the pointer or the keyboard stays on it, a card says where it leads: the site is
 * always the true one, whatever the words of the link say. Its page is read then, not before.
 */
export function AnswerLink({ href, children }: { href: string; children: ReactNode }) {
  const run = usePreviewed();
  const link = (
    <a href={href} target="_blank" rel="noopener noreferrer nofollow">
      {children}
    </a>
  );
  return run ? <Hovered run={run} href={href} link={link} /> : link;
}

function Hovered({ run, href, link }: { run: string; href: string; link: React.JSX.Element }) {
  const [open, setOpen] = useState(false);
  if (!useShowsPreviews()) return link;
  return (
    <HoverCard
      width={320}
      openDelay={350}
      closeDelay={120}
      position="top"
      withinPortal
      shadow="md"
      radius="lg"
      onOpen={() => setOpen(true)}
    >
      <HoverCard.Target>{link}</HoverCard.Target>
      <HoverCard.Dropdown p={0} className="link-hover">
        {open && <Told run={run} href={href} />}
      </HoverCard.Dropdown>
    </HoverCard>
  );
}

function Told({ run, href }: { run: string; href: string }) {
  const t = useTranslations("answer.links");
  const [gone, setGone] = useState(false);
  const { data, isPending } = useLinkPreview(run, href);
  const host = siteOf(href);
  return (
    <div data-testid="link-preview" aria-busy={isPending || undefined}>
      {isPending ? (
        <span className="link-hover-picture link-waits" aria-hidden="true" />
      ) : (
        data?.picture &&
        !gone && (
          <span className="link-hover-picture">
            <PagePicture run={run} picture={data.picture} onGone={() => setGone(true)} />
          </span>
        )
      )}
      <span className="link-hover-words" dir="auto">
        <span className="link-site">
          <SiteIcon key={data?.icon} run={run} icon={data?.icon} />
          <span className="truncate" dir="ltr">
            {host}
          </span>
        </span>
        {data?.title && <span className="link-title">{data.title}</span>}
        {data?.about && <span className="link-about">{data.about}</span>}
        {!isPending && !data?.title && <span className="link-about">{t("nothing")}</span>}
      </span>
    </div>
  );
}

/** Links that come one after another, as cards: two on a line, one on a phone. `instead`: what was written. */
export function LinkCards({ cards, instead }: { cards: LinkCard[]; instead: ReactNode }) {
  const run = usePreviewed();
  const shown = useShowsPreviews();
  return run && shown ? <Cards run={run} cards={cards} /> : instead;
}

function Cards({ run, cards }: { run: string; cards: LinkCard[] }) {
  const { ref, entry } = useIntersection({ rootMargin: "300px" });
  const [seen, setSeen] = useState(false);
  if (entry?.isIntersecting && !seen) setSeen(true);
  const found = useLinkPreviews(
    run,
    cards.map((c) => c.url),
    seen,
  );
  // One without a picture beside others that have one gets the same shape; without any, they are only as tall as
  // their words.
  const pictures = found.some((f) => f.data?.picture);
  return (
    <ul ref={ref} className="link-cards" data-one={cards.length === 1 || undefined} data-testid="link-cards">
      {cards.map((card, i) => (
        <OneCard
          key={i}
          run={run}
          card={card}
          page={found[i]?.data ?? null}
          waits={seen && (found[i]?.isPending ?? false)}
          pictures={pictures}
        />
      ))}
    </ul>
  );
}

function OneCard({
  run,
  card,
  page,
  waits,
  pictures,
}: {
  run: string;
  card: LinkCard;
  page: LinkPreview | null;
  waits: boolean;
  pictures: boolean;
}) {
  const [gone, setGone] = useState(false);
  const host = siteOf(card.url);
  return (
    <li className="link-card" aria-busy={waits || undefined}>
      {pictures && (
        <span className="link-card-picture">
          {page?.picture && !gone ? (
            <PagePicture run={run} picture={page.picture} onGone={() => setGone(true)} />
          ) : (
            <SiteIcon key={page?.icon} run={run} icon={page?.icon} size={36} />
          )}
        </span>
      )}
      <span className="link-card-words" dir="auto">
        <span className="link-site">
          <SiteIcon key={page?.icon} run={run} icon={page?.icon} />
          <span className="truncate" dir="ltr">
            {host}
          </span>
          <IconExternalLink size={13} className="ms-auto shrink-0" aria-hidden="true" />
        </span>
        {/* The whole card is pressed; only its title is the link that is read aloud. */}
        <a href={card.url} target="_blank" rel="noopener noreferrer nofollow" className="link-title">
          {card.title ?? page?.title ?? host}
        </a>
        {card.said.length > 0 ? (
          <span className="link-said">
            <Words content={card.said} />
          </span>
        ) : (
          page?.about && <span className="link-about">{page.about}</span>
        )}
      </span>
    </li>
  );
}
