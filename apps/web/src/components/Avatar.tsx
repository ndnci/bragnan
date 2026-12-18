"use client";

import { useState } from "react";
import { drawnSrc, initials, isDrawn } from "@/lib/avatars";

export interface AvatarLook {
  drawn?: string | null;
  picture_url?: string | null;
}

/**
 * A person, everywhere the app shows one: their picture, else their drawn avatar, else their
 * initials. Decorative by default (their name is written next to it); give `label` when it
 * stands alone.
 */
export function Avatar({
  name,
  avatar,
  size = 32,
  label,
  className = "",
}: {
  name: string;
  avatar?: AvatarLook | null;
  size?: number;
  label?: string;
  className?: string;
}) {
  // A picture that cannot be read (deleted meanwhile, no longer shared) falls back to the initials.
  const [broken, setBroken] = useState<string | null>(null);
  const picture = avatar?.picture_url && avatar.picture_url !== broken ? avatar.picture_url : null;
  const drawn = !picture && isDrawn(avatar?.drawn) ? avatar.drawn : null;
  const a11y = label ? { role: "img", "aria-label": label } : { "aria-hidden": true };
  const box = `inline-grid shrink-0 select-none place-items-center overflow-hidden rounded-full ${className}`;
  const style = { width: size, height: size };

  if (picture || drawn) {
    return (
      <span className={box} style={style} {...a11y} data-avatar={picture ? "picture" : drawn}>
        {/* eslint-disable-next-line @next/next/no-img-element -- small, already sized, same origin */}
        <img
          src={picture ?? drawnSrc(drawn!)}
          alt=""
          width={size}
          height={size}
          draggable={false}
          className="h-full w-full object-cover"
          onError={() => picture && setBroken(picture)}
        />
      </span>
    );
  }
  return (
    <span
      className={`${box} font-semibold`}
      style={{
        ...style,
        fontSize: Math.max(10, Math.round(size * 0.4)),
        color: "var(--accent)",
        background: "color-mix(in srgb, var(--accent) 16%, transparent)",
      }}
      {...a11y}
      data-avatar="initials"
    >
      {initials(name)}
    </span>
  );
}
