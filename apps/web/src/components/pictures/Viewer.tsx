"use client";

import { ActionIcon, Modal, Tooltip, useDirection } from "@mantine/core";
import { useMediaQuery } from "@mantine/hooks";
import { siteOf } from "@bragnan/client/views";
import { IconChevronLeft, IconChevronRight, IconExternalLink } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { type KeyboardEvent, type TouchEvent, useRef } from "react";
import { useHoldsEscape } from "../FormModal";
import { Picture, type Shown } from "./Picture";
import "./pictures.css";

/** A finger that moved less than this, in pixels, was a press. */
const SWIPE = 45;

/** One picture as large as the screen lets it be, and the ones beside it: arrows, keys or a finger. */
export function Viewer({
  pictures,
  at,
  onAt,
}: {
  pictures: readonly Shown[];
  /** The one shown; null: closed. */
  at: number | null;
  onAt: (at: number | null) => void;
}) {
  const t = useTranslations("views");
  const phone = useMediaQuery("(max-width: 639px)");
  const { dir } = useDirection();
  const from = useRef<number | null>(null);
  const shown = at === null ? undefined : pictures[at];
  const many = pictures.length > 1;
  // Escape closes the picture, never the window it was opened from.
  useHoldsEscape(shown !== undefined, () => onAt(null));
  const go = (by: number) => {
    const to = (at ?? 0) + by;
    if (to >= 0 && to < pictures.length) onAt(to);
  };
  // The next one is on the side a text goes to.
  const forward = dir === "rtl" ? -1 : 1;
  const keys = (e: KeyboardEvent) => {
    if (e.key === "ArrowRight") go(forward);
    else if (e.key === "ArrowLeft") go(-forward);
  };
  const lifted = (e: TouchEvent) => {
    const moved = (e.changedTouches[0]?.clientX ?? 0) - (from.current ?? 0);
    if (from.current !== null && Math.abs(moved) > SWIPE) go(moved < 0 ? forward : -forward);
    from.current = null;
  };
  return (
    <Modal
      opened={shown !== undefined}
      onClose={() => onAt(null)}
      closeOnEscape={false}
      onKeyDown={keys}
      fullScreen={phone}
      size="auto"
      centered
      title={shown?.caption ?? t("picture")}
      closeButtonProps={{ "aria-label": t("close") }}
      classNames={{ body: "picture-viewer" }}
    >
      {shown && (
        <>
          <div
            className="picture-large"
            // Two fingers zoom: only one turns the page.
            onTouchStart={(e) => (from.current = e.touches.length === 1 ? e.touches[0]!.clientX : null)}
            onTouchEnd={lifted}
          >
            <Picture key={shown.file ?? shown.src} picture={shown} />
          </div>
          <div className="picture-under">
            {many && (
              <Tooltip label={t("previousPicture")}>
                <ActionIcon
                  variant="default"
                  radius="xl"
                  size="lg"
                  aria-label={t("previousPicture")}
                  aria-disabled={at === 0}
                  data-off={at === 0 || undefined}
                  onClick={() => go(-1)}
                >
                  <IconChevronLeft size={18} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            )}
            {many && (
              <span className="text-sm text-muted tabular-nums" aria-live="polite">
                {t("pictureAt", { at: (at ?? 0) + 1, total: pictures.length })}
              </span>
            )}
            {many && (
              <Tooltip label={t("nextPicture")}>
                <ActionIcon
                  variant="default"
                  radius="xl"
                  size="lg"
                  aria-label={t("nextPicture")}
                  aria-disabled={at === pictures.length - 1}
                  data-off={at === pictures.length - 1 || undefined}
                  onClick={() => go(1)}
                >
                  <IconChevronRight size={18} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            )}
            {shown.link && (
              <a
                href={shown.link}
                target="_blank"
                rel="noopener noreferrer nofollow"
                className="picture-source"
              >
                {siteOf(shown.link)}
                <IconExternalLink size={14} aria-hidden="true" />
              </a>
            )}
          </div>
        </>
      )}
    </Modal>
  );
}
