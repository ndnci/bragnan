"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { IconChevronLeft, IconChevronRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useRef, useState } from "react";
import { Picture, type Shown } from "./Picture";
import "./pictures.css";

/** Pictures side by side that a finger, a wheel, the arrows or the keyboard move, one at a time. */
export function Carousel({
  pictures,
  onOpen,
  label,
}: {
  pictures: readonly Shown[];
  onOpen: (at: number) => void;
  label: string;
}) {
  const t = useTranslations("views");
  const row = useRef<HTMLUListElement>(null);
  const [at, setAt] = useState(0);
  const last = pictures.length - 1;
  /** The one nearest to the middle of what is seen. */
  const moved = () => {
    const el = row.current;
    if (!el) return;
    const middle = el.getBoundingClientRect().left + el.clientWidth / 2;
    const far = [...el.children].map((c) => {
      const box = c.getBoundingClientRect();
      return Math.abs(box.left + box.width / 2 - middle);
    });
    setAt(far.indexOf(Math.min(...far)));
  };
  const go = (to: number) => {
    const el = row.current;
    const one = el?.children[to];
    if (!el || !one) return;
    const box = one.getBoundingClientRect();
    const seen = el.getBoundingClientRect();
    // Only this row moves, never the page.
    el.scrollBy({ left: box.left + box.width / 2 - (seen.left + seen.width / 2) });
  };
  const arrow = (by: -1 | 1) => {
    const off = by < 0 ? at === 0 : at === last;
    const name = t(by < 0 ? "previousPicture" : "nextPicture");
    const Icon = by < 0 ? IconChevronLeft : IconChevronRight;
    return (
      <Tooltip label={name}>
        <ActionIcon
          variant="default"
          radius="xl"
          size="lg"
          aria-label={name}
          aria-disabled={off}
          data-off={off || undefined}
          onClick={() => go(at + by)}
        >
          <Icon size={18} className="rtl:-scale-x-100" aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
    );
  };
  return (
    <div className="picture-carousel">
      <ul ref={row} onScroll={moved} aria-label={label}>
        {pictures.map((p, i) => (
          <li key={i} aria-current={i === at || undefined}>
            <Picture picture={p} small onOpen={() => onOpen(i)} />
            {p.caption && <span className="text-xs text-muted">{p.caption}</span>}
          </li>
        ))}
      </ul>
      {last > 0 && (
        <div className="picture-under">
          {arrow(-1)}
          <span className="text-sm text-muted tabular-nums">
            {t("pictureAt", { at: at + 1, total: pictures.length })}
          </span>
          {arrow(1)}
        </div>
      )}
    </div>
  );
}
