"use client";

import { useMediaQuery } from "@mantine/hooks";
import { useEffect, useRef } from "react";
import { usePointerLight } from "@/lib/pointerLight";

/**
 * A soft light that follows the mouse, with our own pointer (globals.css). Nothing on touch
 * screens, and it can be turned off in My Bragnan, Profile. `color` is that of the sphere.
 */
export function PointerLight({ color }: { color: string }) {
  const wanted = usePointerLight();
  const mouse = useMediaQuery("(hover: hover) and (pointer: fine)", false) ?? false;
  const on = wanted && mouse;
  const light = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!on) return;
    const root = document.documentElement;
    root.dataset.pointer = "light";
    let frame = 0;
    const onMove = (e: PointerEvent) => {
      if (e.pointerType !== "mouse") return;
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const el = light.current;
        if (!el) return;
        el.style.transform = `translate3d(${e.clientX}px, ${e.clientY}px, 0)`;
        el.dataset.on = "true";
      });
    };
    const onLeave = () => {
      if (light.current) light.current.dataset.on = "false";
    };
    window.addEventListener("pointermove", onMove, { passive: true });
    root.addEventListener("pointerleave", onLeave);
    return () => {
      delete root.dataset.pointer;
      cancelAnimationFrame(frame);
      window.removeEventListener("pointermove", onMove);
      root.removeEventListener("pointerleave", onLeave);
    };
  }, [on]);

  if (!on) return null;
  return (
    <div
      ref={light}
      aria-hidden="true"
      className="pointer-light"
      style={{ "--pointer-color": color } as React.CSSProperties}
    />
  );
}
