"use client";

import { Button } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useEffect } from "react";
import { useUi } from "@/lib/store";

const steps = ["sphere", "composer", "settings"] as const;

/** Whether the guide was finished or dismissed on this device. */
export function guideDone(): boolean {
  try {
    return localStorage.getItem("bragnan.guide.done") === "1";
  } catch {
    return false;
  }
}

/** Interactive guide, distinct from setup; replayable from the header or Settings. */
export function Guide() {
  const t = useTranslations("guide");
  const step = useUi((s) => s.guideStep);
  const setStep = useUi((s) => s.setGuideStep);
  const setMenuOpen = useUi((s) => s.setMenuOpen);

  useEffect(() => {
    if (step === 0) setMenuOpen(true);
  }, [step, setMenuOpen]);

  if (step === null) return null;
  const id = steps[step];
  if (!id) return null;
  const last = step === steps.length - 1;
  const done = () => {
    setStep(null);
    try {
      localStorage.setItem("bragnan.guide.done", "1");
    } catch {
      /* storage unavailable: guide simply shows again next time */
    }
  };

  return (
    <aside
      role="dialog"
      aria-labelledby="guide-title"
      className="fixed right-6 top-[85px] z-[8] max-w-[280px] rounded-2xl border border-line bg-surface p-4 shadow-[var(--shadow)] max-sm:right-3 max-sm:top-16"
    >
      <strong id="guide-title">{t(`steps.${id}.title`)}</strong>
      <p className="my-2 text-xs leading-relaxed text-muted">{t(`steps.${id}.body`)}</p>
      <div className="flex gap-2">
        <Button size="xs" onClick={() => (last ? done() : setStep(step + 1))}>
          {last ? t("dismiss") : t("next")}
        </Button>
        {!last && (
          <Button size="xs" variant="subtle" onClick={done}>
            {t("dismiss")}
          </Button>
        )}
      </div>
    </aside>
  );
}
