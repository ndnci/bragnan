"use client";

import { notifications } from "@mantine/notifications";
import { useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { errorMessage } from "@/lib/errors";

/** A titled section of a panel. Every card uses the same padding and gaps (spacing consistency). */
export function Card({
  id,
  title,
  intro,
  actions,
  children,
}: {
  id: string;
  title: string;
  intro?: string;
  /** Right-aligned controls next to the title. */
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="flex flex-col gap-4 rounded-2xl border border-line bg-bg p-4" aria-labelledby={id}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h3 id={id} className="m-0 text-[15px] font-semibold">
            {title}
          </h3>
          {intro && <p className="m-0 mt-1 text-xs text-muted">{intro}</p>}
        </div>
        {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
      </div>
      {children}
    </section>
  );
}

/** Placeholder for an empty list. */
export function Empty({ children }: { children: ReactNode }) {
  return (
    <p className="m-0 rounded-xl border border-dashed border-line px-3 py-2 text-xs text-muted">{children}</p>
  );
}

export function useNotify() {
  const tc = useTranslations();
  return {
    error: (e: unknown) =>
      notifications.show({
        message: errorMessage(e, tc),
        color: "red",
        closeButtonProps: { "aria-label": tc("common.close") },
      }),
    warn: (message: string) =>
      notifications.show({
        message,
        color: "yellow",
        closeButtonProps: { "aria-label": tc("common.close") },
      }),
    saved: (message?: string) =>
      notifications.show({
        message: message ?? tc("common.saved"),
        color: "accent",
        closeButtonProps: { "aria-label": tc("common.close") },
      }),
  };
}
