"use client";

import { ActionIcon, Loader, Tooltip } from "@mantine/core";
import { useReducedMotion } from "@mantine/hooks";
import { IconCheck, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useEffectEvent, useRef, useState, type RefObject } from "react";
import type { Meter } from "@/lib/microphone";
import { barHeight, clock, glide, loudness } from "@bragnan/client/waveform";
import type { VoicePhase } from "./useVoice";

const BARS = 47;
/** One band for each bar from the middle outwards. */
const BANDS = 24;
/** A bar at rest, in pixels, and what the loudest voice adds. */
const REST = 3;
const REACH = 27;

/**
 * The microphone while someone speaks: the waves, the time, and the two ways to end. It shows what
 * the microphone measures and nothing else: no voice, no movement.
 */
export function VoicePill({
  phase,
  meter,
  focus,
  onFinish,
  onCancel,
}: {
  phase: Exclude<VoicePhase, "idle">;
  meter: RefObject<Meter | null>;
  /** Take the keyboard: it was opened by the person, not by a conversation that goes on. */
  focus: boolean;
  onFinish: () => void;
  onCancel: () => void;
}) {
  const t = useTranslations("composer.voice");
  const finish = useRef<HTMLButtonElement>(null);
  const busy = phase === "transcribing";

  useEffect(() => {
    if (focus) finish.current?.focus();
  }, [focus]);

  const onEscape = useEffectEvent((e: KeyboardEvent) => {
    // In a panel opened over it, Escape closes the panel.
    if (e.key !== "Escape" || document.activeElement?.closest('[role="dialog"]')) return;
    e.preventDefault();
    onCancel();
  });
  useEffect(() => {
    const listen = (e: KeyboardEvent) => onEscape(e);
    // Before anything else: an open tooltip would keep Escape to itself.
    window.addEventListener("keydown", listen, true);
    return () => window.removeEventListener("keydown", listen, true);
  }, []);

  return (
    <div
      role="group"
      aria-label={t("label")}
      data-testid="voice-pill"
      data-phase={phase}
      className="voice-pill flex h-[58px] w-full items-center gap-2.5 rounded-full border border-line bg-surface px-2 shadow-[var(--shadow)]"
    >
      <Tooltip label={t("cancel")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={40}
          radius="xl"
          aria-label={t("cancel")}
          onClick={onCancel}
        >
          <IconX size={19} stroke={1.7} />
        </ActionIcon>
      </Tooltip>
      <div className="flex h-full min-w-0 flex-1 items-center justify-center" aria-hidden="true">
        {phase === "listening" ? (
          <Waves meter={meter} />
        ) : (
          <span className="flex items-center gap-2.5 truncate text-[13px] text-muted">
            <Loader size={16} color="accent" />
            {t(phase)}
          </span>
        )}
      </div>
      <Elapsed running={phase === "listening"} />
      <Tooltip label={busy ? t("transcribing") : t("finish")}>
        {/* Stays focusable while it works: the keyboard is not thrown back to the page. */}
        <ActionIcon
          ref={finish}
          size={42}
          radius="xl"
          aria-label={t("finish")}
          aria-disabled={busy || undefined}
          style={busy ? { opacity: 0.45, cursor: "inherit" } : undefined}
          onClick={busy ? undefined : onFinish}
        >
          <IconCheck size={20} stroke={2} />
        </ActionIcon>
      </Tooltip>
    </div>
  );
}

/** The time spent listening; it stops, and stays, when listening does. */
function Elapsed({ running }: { running: boolean }) {
  const t = useTranslations("composer.voice");
  const [seconds, setSeconds] = useState(0);
  useEffect(() => {
    if (!running) return;
    const from = performance.now();
    const timer = window.setInterval(() => setSeconds((performance.now() - from) / 1000), 250);
    return () => window.clearInterval(timer);
  }, [running]);
  return (
    <span role="timer" aria-label={t("elapsed")} className="text-[13px] text-muted tabular-nums">
      {clock(seconds)}
    </span>
  );
}

/**
 * The bars, drawn at each frame straight on the page: React renders them once. With reduced motion
 * they keep their size, and only their colour follows the voice.
 */
function Waves({ meter }: { meter: RefObject<Meter | null> }) {
  const box = useRef<HTMLDivElement>(null);
  const still = useReducedMotion() ?? false;
  useEffect(() => {
    const bars = Array.from(box.current?.children ?? []) as HTMLElement[];
    const heights = new Float32Array(bars.length);
    const bands = new Float32Array(BANDS);
    let last = performance.now();
    let frame = requestAnimationFrame(function draw(now) {
      frame = requestAnimationFrame(draw);
      const ms = Math.min(100, now - last);
      last = now;
      const loud = loudness(meter.current?.level() ?? 0);
      if (loud > 0) meter.current?.bands(bands);
      bars.forEach((bar, i) => {
        const before = heights[i] ?? 0;
        const height = glide(
          before,
          still ? loud : barHeight(i, bars.length, loud, bands),
          still ? ms / 4 : ms,
        );
        if (height === before) return;
        heights[i] = height;
        if (!still) bar.style.height = `${REST + height * REACH}px`;
        bar.style.opacity = String(0.35 + 0.65 * Math.min(1, height * 2));
      });
    });
    return () => cancelAnimationFrame(frame);
  }, [meter, still]);
  return (
    <div
      ref={box}
      data-testid="voice-waves"
      className="flex h-8 w-full items-center justify-center gap-[3px]"
    >
      {Array.from({ length: BARS }, (_, i) => (
        <span
          key={i}
          className={`w-[3px] shrink-0 rounded-full bg-accent ${
            // Narrow screens keep the middle.
            Math.abs(i - (BARS - 1) / 2) > 15 ? "max-sm:hidden" : ""
          }`}
          style={{ height: REST, opacity: 0.35 }}
        />
      ))}
    </div>
  );
}
