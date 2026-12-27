"use client";

import { Button, CloseButton } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Notice } from "@/components/Notice";
import { findPlace, follow, placeElement, useGuide, type GuideStep } from "@/lib/guide";

/**
 * The guide: the screen goes dark except for one real control, with a few words beside it. It opens
 * the panel the control is in, follows it when it moves, and using the control goes on to the next
 * step. The tour of the first visit and what the agent shows (`show_in_app`) are the same thing.
 */
export function Guide() {
  const steps = useGuide((s) => s.steps);
  const at = useGuide((s) => s.at);
  const step = steps[at];
  if (!step) return null;
  return <Spotlight step={step} at={at} count={steps.length} />;
}

function Spotlight({ step, at, count }: { step: GuideStep; at: number; count: number }) {
  const t = useTranslations("guide");
  const tc = useTranslations();
  const go = useGuide((s) => s.go);
  const stop = useGuide((s) => s.stop);
  const veil = useRef<HTMLDivElement>(null);
  const ring = useRef<HTMLDivElement>(null);
  const card = useRef<HTMLDivElement>(null);
  const [missing, setMissing] = useState<string | null>(null);
  const last = at === count - 1;
  const { place } = step;
  const label = findPlace(place)?.label;

  useEffect(() => {
    const nodes = { veil: veil.current!, ring: ring.current!, card: card.current! };
    let focus: ReturnType<typeof setTimeout> | undefined;
    const speak = () => {
      // After the menu or the panel took the focus for itself: the words are read out, and the
      // arrow keys work at once.
      focus = setTimeout(() => card.current?.focus({ preventScroll: true }), 120);
    };
    const unfollow = follow(place, nodes, {
      found: speak,
      missing: () => {
        setMissing(place);
        speak();
      },
    });
    return () => {
      unfollow();
      clearTimeout(focus);
    };
  }, [place, at]);

  useEffect(() => {
    // Using the control itself goes on (typing in a field does not).
    const onClick = (e: MouseEvent) => {
      const el = placeElement(place);
      if (!(e.target instanceof Element) || !el?.contains(e.target)) return;
      if (e.target.closest("input, textarea") || el.querySelector("textarea")) return;
      setTimeout(() => go(at + 1), last ? 0 : 350);
    };
    const onKey = (e: KeyboardEvent) => {
      const typing = e.target instanceof Element && e.target.closest("input, textarea, [contenteditable]");
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        stop();
      } else if (typing || e.altKey || e.ctrlKey || e.metaKey) return;
      else if (e.key === "ArrowRight") go(at + 1);
      else if (e.key === "ArrowLeft" && at > 0) go(at - 1);
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    document.addEventListener("click", onClick);
    window.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("click", onClick);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [place, at, last, go, stop]);

  // Over everything, panels included.
  return createPortal(
    // The menu around the sphere stays open while the guide talks about it.
    <div data-keeps-menu data-testid="guide" className="fixed inset-0 z-[500] pointer-events-none">
      <div ref={veil} className="guide-veil pointer-events-auto absolute inset-0" aria-hidden="true" />
      <div ref={ring} className="guide-ring absolute left-0 top-0" aria-hidden="true" />
      <div
        ref={card}
        role="dialog"
        tabIndex={-1}
        aria-labelledby="guide-title"
        aria-describedby="guide-text"
        data-mantine-stop-propagation="true"
        className="guide-card pointer-events-auto absolute left-0 top-0 w-[min(330px,calc(100vw-24px))] rounded-2xl border border-line bg-surface p-4 opacity-0 shadow-[var(--shadow)] outline-none"
      >
        <div className="flex items-start justify-between gap-3">
          <strong id="guide-title" className="text-[15px] font-semibold leading-snug">
            {step.words ? t(`tour.${step.words}.title`) : label ? tc(label) : t("title")}
          </strong>
          <CloseButton size="sm" aria-label={t("leave")} onClick={stop} />
        </div>
        <p id="guide-text" className="m-0 mt-1.5 whitespace-pre-wrap text-[13px] leading-relaxed text-muted">
          {step.words ? t(`tour.${step.words}.body`) : step.text}
        </p>
        {missing === place && (
          <Notice tone="warn" role="status" className="mt-2">
            {t("missing")}
          </Notice>
        )}
        <div className="mt-3.5 flex items-center justify-between gap-3">
          <span className="text-xs text-muted">
            {count > 1 ? t("progress", { at: at + 1, count }) : null}
          </span>
          <div className="flex gap-2">
            {at > 0 && (
              <Button size="xs" variant="default" onClick={() => go(at - 1)}>
                {t("back")}
              </Button>
            )}
            <Button size="xs" onClick={() => go(at + 1)}>
              {last ? t("done") : t("next")}
            </Button>
          </div>
        </div>
      </div>
    </div>,
    document.body,
  );
}
