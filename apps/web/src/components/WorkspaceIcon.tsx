"use client";

import { useTranslations } from "next-intl";
import { useState } from "react";
import { useMe } from "@/lib/api";
import { initials } from "@/lib/avatars";
import {
  SYMBOLS,
  colorOf,
  pickWorkspace,
  useChosenWorkspace,
  workspaceLabel,
  type WorkspaceLook,
} from "@/lib/workspaces";

/**
 * A workspace, everywhere the app names one: its picture, else its symbol, else its first letter,
 * in its colour, on a rounded square. Decorative: its name is written next to it.
 */
export function WorkspaceIcon({
  workspace,
  size = 24,
  className = "",
}: {
  workspace: Pick<WorkspaceLook, "kind" | "name" | "default_name" | "icon">;
  size?: number;
  className?: string;
}) {
  const label = useWorkspaceLabel();
  const [broken, setBroken] = useState<string | null>(null);
  const { icon } = workspace;
  const picture = icon.picture_url && icon.picture_url !== broken ? icon.picture_url : null;
  const radius = Math.max(4, Math.round(size * 0.28));
  const box = `inline-grid shrink-0 select-none place-items-center overflow-hidden ${className}`;
  if (picture) {
    return (
      <span className={box} style={{ width: size, height: size, borderRadius: radius }} aria-hidden="true">
        {/* eslint-disable-next-line @next/next/no-img-element -- small, already sized, same origin */}
        <img
          src={picture}
          alt=""
          width={size}
          height={size}
          draggable={false}
          className="h-full w-full object-cover"
          onError={() => setBroken(picture)}
        />
      </span>
    );
  }
  const color = colorOf(icon);
  const Glyph = icon.symbol ? SYMBOLS[icon.symbol] : undefined;
  return (
    <span
      className={`${box} font-semibold`}
      style={{
        width: size,
        height: size,
        borderRadius: radius,
        fontSize: Math.max(10, Math.round(size * 0.5)),
        background: `var(--mantine-color-${color}-light)`,
        color: `var(--mantine-color-${color}-light-color)`,
      }}
      aria-hidden="true"
      data-workspace-icon={icon.symbol ?? "letter"}
    >
      {Glyph ? (
        <Glyph size={Math.round(size * 0.62)} stroke={1.8} />
      ) : (
        Array.from(initials(label(workspace)))[0]
      )}
    </span>
  );
}

/** Names a workspace in the reader's language when it kept its default name. */
export function useWorkspaceLabel() {
  const t = useTranslations("workspaces");
  return (w: Pick<WorkspaceLook, "kind" | "name" | "default_name">) => workspaceLabel(w, t("personal"));
}

/** The workspace open on this device (the personal one until another is chosen). */
export function useCurrentWorkspace() {
  const { data: me } = useMe();
  const chosen = useChosenWorkspace();
  return me ? pickWorkspace(me.workspaces, chosen) : undefined;
}
