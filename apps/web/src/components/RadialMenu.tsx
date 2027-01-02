"use client";

import { useMediaQuery } from "@mantine/hooks";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from "react";
import { useMe } from "@/lib/api";
import { isNear, menuFor, orbitalAngle, ringFits } from "@/lib/menu";
import { useUi } from "@/lib/store";

/** One turn of the hand, opening or closing (milliseconds). */
const TURN_MS = 380;
/** Room one item needs on the circle: its width (below 640 px wide, smaller items). */
const ITEM = 72;
const ITEM_SMALL = 58;

/**
 * Orbital menu around the sphere: 360°, first item at 6 o'clock, regular spacing. It opens like the
 * hand of a clock: the items leave 6 o'clock together, clockwise, and each stops at its place;
 * closing plays it backwards (globals.css, `.orbit`).
 * Keyboard: arrows move around the circle, Home/End jump, Escape closes and returns focus to the sphere.
 * Below 380px wide, or when the circle is too small for its items, it is replaced by an accessible
 * vertical list.
 */
export function RadialMenu({
  areaSize,
  orbButton,
}: {
  areaSize: number;
  orbButton: React.RefObject<HTMLButtonElement | null>;
}) {
  const t = useTranslations("menu");
  const { data: me } = useMe();
  const items = menuFor(me);
  const open = useUi((s) => s.menuOpen);
  const setMenuOpen = useUi((s) => s.setMenuOpen);
  const openPanel = useUi((s) => s.openPanel);
  const narrow = useMediaQuery("(max-width: 379px)") ?? false;
  const small = useMediaQuery("(max-width: 639px)") ?? false;
  const radius = areaSize * 0.445;
  // A window too low for the circle (its items would cover each other) gets the list as well.
  const compact = narrow || (areaSize > 0 && !ringFits(radius, items.length, small ? ITEM_SMALL : ITEM));
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const [focusIndex, setFocusIndex] = useState(0);

  useEffect(() => {
    // Focusing the first item triggers its onFocus handler, which updates focusIndex.
    if (open) requestAnimationFrame(() => refs.current[0]?.focus({ preventScroll: true }));
  }, [open]);

  // A click away closes the menu; one just beside a button is a miss, and changes nothing.
  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      const buttons = [orbButton.current, ...refs.current].filter((b) => b !== null);
      if (
        isNear(
          e.clientX,
          e.clientY,
          buttons.map((b) => b.getBoundingClientRect()),
        )
      )
        return;
      // The guide talks about the menu while it is open.
      if (e.target instanceof Element && e.target.closest("[data-keeps-menu]")) return;
      setMenuOpen(false);
    };
    document.addEventListener("pointerdown", onDown);
    return () => document.removeEventListener("pointerdown", onDown);
  }, [open, orbButton, setMenuOpen]);

  const close = () => {
    setMenuOpen(false);
    orbButton.current?.focus();
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const n = items.length;
    let next = focusIndex;
    if (e.key === "ArrowRight" || e.key === "ArrowDown") next = (focusIndex + 1) % n;
    else if (e.key === "ArrowLeft" || e.key === "ArrowUp") next = (focusIndex - 1 + n) % n;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = n - 1;
    else if (e.key === "Escape") {
      e.preventDefault();
      close();
      return;
    } else return;
    e.preventDefault();
    setFocusIndex(next);
    refs.current[next]?.focus();
  };

  if (compact) {
    if (!open) return null;
    return (
      <div
        role="menu"
        aria-label={t("label")}
        onKeyDown={onKeyDown}
        // Above the composer, and above the demo's card when there is one (globals.css).
        style={
          { "--under": "calc(var(--composer-height, 150px) + var(--note-room, 0px) + 12px)" } as CSSProperties
        }
        className="fixed inset-x-3 bottom-(--under) z-20 mx-auto max-h-[min(50dvh,100dvh-var(--under)-68px)] max-w-sm overflow-auto rounded-2xl border border-line bg-surface p-2 shadow-[var(--shadow)]"
      >
        {items.map(({ id, icon: Icon }, i) => (
          <button
            key={id}
            ref={(el) => {
              refs.current[i] = el;
            }}
            role="menuitem"
            data-guide={`menu.${id}`}
            tabIndex={i === focusIndex ? 0 : -1}
            onFocus={() => setFocusIndex(i)}
            onClick={() => openPanel(id)}
            className="flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-start text-ink hover:bg-surface-2"
          >
            <Icon size={20} stroke={1.6} className="text-accent" aria-hidden="true" />
            <span className="flex flex-col">
              <span className="text-sm font-medium">{t(`items.${id}.label`)}</span>
              <span className="text-xs text-muted">{t(`items.${id}.description`)}</span>
            </span>
          </button>
        ))}
      </div>
    );
  }

  return (
    <div
      className="orbit pointer-events-none absolute inset-0"
      role={open ? "menu" : undefined}
      aria-label={open ? t("label") : undefined}
      data-open={open}
      onKeyDown={onKeyDown}
      // In units of the sphere's area (a size container): the circle keeps to the sphere while it
      // grows or shrinks, whatever size the menu was chosen for.
      style={{ "--turn-ms": `${TURN_MS}ms`, "--radius": "44.5cqi" } as CSSProperties}
    >
      <div className="orbit-ring absolute left-1/2 top-1/2 aspect-square w-[89%] rounded-full border border-dashed border-line" />
      {items.map(({ id, icon: Icon }, i) => {
        const label = t(`items.${id}.label`);
        return (
          <button
            key={id}
            ref={(el) => {
              refs.current[i] = el;
            }}
            role="menuitem"
            aria-label={label}
            data-guide={`menu.${id}`}
            title={t(`items.${id}.description`)}
            tabIndex={open ? (i === focusIndex ? 0 : -1) : -1}
            aria-hidden={!open}
            onClick={() => openPanel(id)}
            onFocus={() => setFocusIndex(i)}
            className="orbit-item group absolute left-1/2 top-1/2 z-[3] flex min-w-[72px] flex-col items-center gap-1.5 whitespace-nowrap text-muted hover:text-accent focus-visible:text-accent focus-visible:outline-none max-sm:min-w-[55px] max-sm:gap-0.5"
            style={
              {
                "--end": `${orbitalAngle(i, items.length)}deg`,
                "--share": i / items.length,
                // The hand carries the items still to place on top.
                zIndex: 3 + i,
              } as CSSProperties
            }
          >
            <span className="grid h-[43px] w-[43px] place-items-center rounded-[15px] border border-line bg-surface shadow-sm transition-colors group-hover:border-accent group-focus-visible:border-accent group-focus-visible:outline-2 group-focus-visible:outline-offset-2 group-focus-visible:outline-accent max-sm:h-[33px] max-sm:w-[33px] max-sm:rounded-xl">
              <Icon size={20} stroke={1.55} aria-hidden="true" />
            </span>
            <span className="orbit-label text-[11px] leading-tight font-medium max-sm:text-[9px]">
              {label}
            </span>
          </button>
        );
      })}
    </div>
  );
}
