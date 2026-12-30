"use client";

import { useTranslations } from "next-intl";
import { useReducedMotion } from "@mantine/hooks";
import { useId, useRef, type KeyboardEvent, type PointerEvent, type Ref, type RefObject } from "react";
import type { OrbSpin } from "@bragnan/presence/orbSpin";
import type { Private } from "@/lib/requestLimits";
import { useUi, type PresenceState } from "@/lib/store";
import { useWebGL } from "@/lib/webgl";
import { PrivateIcon } from "../PrivateIcon";
import { tintedHex } from "@bragnan/presence/tint";
import { useTint } from "@/lib/accent";
import { sphereTargets, stateColor, type SphereTheme } from "@bragnan/presence/states";

/** Further than this, the hand turns the sphere; nearer, it was a click (pixels). */
const DRAG_THRESHOLD = 6;

const ARROWS: Record<string, [-1 | 0 | 1, -1 | 0 | 1]> = {
  ArrowRight: [1, 0],
  ArrowLeft: [-1, 0],
  ArrowDown: [0, 1],
  ArrowUp: [0, -1],
};

/**
 * The button the sphere is drawn on (universe/UniverseCanvas.tsx): a click opens the menu, a drag
 * turns the sphere and lets it go with its speed, the arrow keys push it.
 */
export function Orb({
  ref,
  spin,
  state,
  theme,
  mark,
}: {
  ref: Ref<HTMLButtonElement>;
  spin: RefObject<OrbSpin>;
  state: PresenceState;
  theme: SphereTheme;
  /** The request on screen is private, and how. */
  mark: Private | null;
}) {
  const t = useTranslations("menu");
  const menuOpen = useUi((s) => s.menuOpen);
  const setMenuOpen = useUi((s) => s.setMenuOpen);
  const webgl = useWebGL();
  // Where movement is unwanted the sphere follows the hand, and stops with it.
  const still = useReducedMotion() ?? false;
  const hint = useId();
  const held = useRef<{ id: number; x: number; y: number; far: number } | null>(null);
  const dragged = useRef(false);

  const onPointerDown = (e: PointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0) return;
    held.current = { id: e.pointerId, x: e.clientX, y: e.clientY, far: 0 };
    dragged.current = false;
  };
  const onPointerMove = (e: PointerEvent<HTMLButtonElement>) => {
    const h = held.current;
    if (!h || h.id !== e.pointerId) return;
    const [dx, dy] = [e.clientX - h.x, e.clientY - h.y];
    if (!dragged.current) {
      if (Math.hypot(dx, dy) < DRAG_THRESHOLD) return;
      dragged.current = true;
      // Kept until it is let go, even outside the sphere.
      e.currentTarget.setPointerCapture(e.pointerId);
      spin.current.grab(e.timeStamp);
    }
    spin.current.drag(dx, dy, e.currentTarget.offsetWidth / 2, e.timeStamp);
    h.x = e.clientX;
    h.y = e.clientY;
  };
  const letGo = (e: PointerEvent<HTMLButtonElement>, cancelled: boolean) => {
    if (held.current?.id !== e.pointerId) return;
    held.current = null;
    spin.current.release(e.timeStamp, cancelled || still);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const push = ARROWS[e.key];
    if (!push) return;
    e.preventDefault();
    spin.current.push(...push, still);
  };

  return (
    <button
      ref={ref}
      type="button"
      aria-label={menuOpen ? t("close") : t("open")}
      aria-expanded={menuOpen}
      aria-haspopup="menu"
      aria-describedby={hint}
      data-guide="sphere"
      data-state={state}
      data-private={mark ?? undefined}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={(e) => letGo(e, false)}
      onPointerCancel={(e) => letGo(e, true)}
      onClick={() => {
        // The click that ends a drag is not a wish to open the menu.
        if (dragged.current) dragged.current = false;
        else setMenuOpen(!menuOpen);
      }}
      onKeyDown={onKeyDown}
      className="orb relative grid aspect-square w-full touch-none select-none place-items-center rounded-full p-0 transition-transform duration-400 hover:scale-[1.025]"
    >
      <span id={hint} className="sr-only">
        {t("turn")}
      </span>
      {webgl === false && <OrbFallback state={state} theme={theme} mark={mark} />}
    </button>
  );
}

/** Without WebGL: a layered gradient orb that still shows the state by its colour and its light. */
function OrbFallback({
  state,
  theme,
  mark,
}: {
  state: PresenceState;
  theme: SphereTheme;
  mark: Private | null;
}) {
  const tint = useTint();
  const t = sphereTargets[state];
  const color = stateColor(theme, t.state, tint);
  // The sphere is of the night on both pages (palettes, @bragnan/presence/states).
  const night = theme === "dark" ? "var(--bg)" : tintedHex("#1a1638", tint);
  return (
    <span
      aria-hidden="true"
      data-beats={t.beats || undefined}
      className="absolute inset-0 grid place-items-center rounded-full text-white transition-[background,box-shadow] duration-500"
      style={{
        background: mark
          ? `radial-gradient(circle at 50% 45%, color-mix(in srgb, ${color} 30%, #15142a) 0%, #15142a 70%)`
          : `radial-gradient(circle at 32% 30%, color-mix(in srgb, ${color} 55%, white) 0%, color-mix(in srgb, ${color} 45%, ${night}) 38%, color-mix(in srgb, ${color} 16%, ${night}) 78%)`,
        boxShadow: `inset 0 0 60px color-mix(in srgb, ${color} 45%, transparent), 0 0 90px 10px color-mix(in srgb, ${color} 38%, transparent)`,
        filter: t.dim > 0 ? "grayscale(0.8) brightness(0.8)" : undefined,
      }}
    >
      {mark && <PrivateIcon how={mark} size="52%" />}
    </span>
  );
}
