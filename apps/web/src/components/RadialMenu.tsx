"use client";

import { useMediaQuery } from "@mantine/hooks";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { menuItems, orbitalPosition } from "@/lib/menu";
import { useUi } from "@/lib/store";

/**
 * Orbital menu around the sphere: 360°, first item at 6 o'clock, regular spacing.
 * Keyboard: arrows move around the circle, Home/End jump, Escape closes and returns focus to the sphere.
 * Below 380px wide the circle is replaced by an accessible vertical list.
 */
export function RadialMenu({
  areaSize,
  orbButton,
}: {
  areaSize: number;
  orbButton: React.RefObject<HTMLButtonElement | null>;
}) {
  const t = useTranslations("menu");
  const open = useUi((s) => s.menuOpen);
  const setMenuOpen = useUi((s) => s.setMenuOpen);
  const openPanel = useUi((s) => s.openPanel);
  const compact = useMediaQuery("(max-width: 379px)") ?? false;
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const [focusIndex, setFocusIndex] = useState(0);

  useEffect(() => {
    // Focusing the first item triggers its onFocus handler, which updates focusIndex.
    if (open) requestAnimationFrame(() => refs.current[0]?.focus());
  }, [open]);

  const close = () => {
    setMenuOpen(false);
    orbButton.current?.focus();
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const n = menuItems.length;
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

  const radius = areaSize * 0.445;

  if (compact) {
    if (!open) return null;
    return (
      <div
        role="menu"
        aria-label={t("label")}
        onKeyDown={onKeyDown}
        className="fixed inset-x-3 bottom-40 z-20 max-h-[50dvh] overflow-auto rounded-2xl border border-line bg-surface p-2 shadow-[var(--shadow)]"
      >
        {menuItems.map(({ id, icon: Icon }, i) => (
          <button
            key={id}
            ref={(el) => {
              refs.current[i] = el;
            }}
            role="menuitem"
            tabIndex={i === focusIndex ? 0 : -1}
            onFocus={() => setFocusIndex(i)}
            onClick={() => openPanel(id)}
            className="flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-left text-ink hover:bg-surface-2"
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
      className="pointer-events-none absolute inset-0"
      role={open ? "menu" : undefined}
      aria-label={open ? t("label") : undefined}
      onKeyDown={onKeyDown}
    >
      <div
        className="absolute left-1/2 top-1/2 aspect-square rounded-full border border-dashed border-line transition-all duration-300"
        style={{
          width: "89%",
          transform: `translate(-50%, -50%) scale(${open ? 1 : 0.7})`,
          opacity: open ? 1 : 0,
        }}
      />
      {menuItems.map(({ id, icon: Icon }, i) => {
        const { x, y } = orbitalPosition(i, menuItems.length, radius);
        const label = t(`items.${id}.label`);
        return (
          <button
            key={id}
            ref={(el) => {
              refs.current[i] = el;
            }}
            role="menuitem"
            aria-label={label}
            title={t(`items.${id}.description`)}
            tabIndex={open ? (i === focusIndex ? 0 : -1) : -1}
            aria-hidden={!open}
            onClick={() => openPanel(id)}
            onFocus={() => setFocusIndex(i)}
            className="group absolute left-1/2 top-1/2 z-[3] flex min-w-[76px] flex-col items-center gap-1.5 whitespace-nowrap text-muted transition-[transform,opacity] duration-300 ease-[cubic-bezier(.2,.8,.2,1)] hover:text-accent focus-visible:text-accent max-sm:min-w-[55px] max-sm:gap-0.5"
            style={{
              transform: open
                ? `translate(calc(-50% + ${x}px), calc(-50% + ${y}px)) scale(1)`
                : "translate(-50%, -50%) scale(0.6)",
              opacity: open ? 1 : 0,
              pointerEvents: open ? "auto" : "none",
            }}
          >
            <span className="grid h-[43px] w-[43px] place-items-center rounded-[15px] border border-line bg-surface shadow-sm group-hover:border-accent group-focus-visible:border-accent max-sm:h-[33px] max-sm:w-[33px] max-sm:rounded-xl">
              <Icon size={20} stroke={1.55} aria-hidden="true" />
            </span>
            <span className="text-[11px] font-medium max-sm:text-[9px]">{label}</span>
          </button>
        );
      })}
    </div>
  );
}
