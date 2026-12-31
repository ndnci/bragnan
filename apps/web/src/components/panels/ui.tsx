"use client";

import { Skeleton } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { blockedOf } from "@bragnan/client/blocks";
import { ApiError } from "@bragnan/sdk";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { BlockedNote } from "../run/BlockedNote";

/** A titled section of a panel. Every card uses the same padding and gaps (spacing consistency). */
export function Card({
  id,
  title,
  badge,
  intro,
  actions,
  children,
}: {
  id: string;
  title: string;
  /** A short mark beside the title. */
  badge?: ReactNode;
  intro?: string;
  /** Right-aligned controls next to the title. */
  actions?: ReactNode;
  /** Left out for a card that is only a title, a line and a button. */
  children?: ReactNode;
}) {
  return (
    <section className="flex flex-col gap-4 rounded-2xl border border-line bg-bg p-4" aria-labelledby={id}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 sm:flex-[1_1_280px]">
          <div className="flex flex-wrap items-center gap-2">
            <h3 id={id} className="m-0 text-[15px] font-semibold">
              {title}
            </h3>
            {badge}
          </div>
          {intro && <p className="m-0 mt-1 text-xs text-muted">{intro}</p>}
        </div>
        {actions && (
          <div className="flex flex-wrap items-center gap-2" data-place-acts>
            {actions}
          </div>
        )}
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

const full = (e: unknown) => (e instanceof ApiError ? blockedOf(e.blocked) : null);

export function useNotify() {
  const tc = useTranslations();
  return {
    // A refusal about one field (an app another version of Bragnan needs…) says what it is.
    // What is full comes with its ways out, and time to press one (ADR-0142).
    error: (e: unknown) =>
      notifications.show({
        ...(full(e) && { autoClose: 15_000 }),
        message: full(e) ? (
          <BlockedNote blocked={full(e)!} />
        ) : (
          (Object.values(fieldErrors(e, tc))[0] ?? errorMessage(e, tc))
        ),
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

/** Rows of a list while it loads: the same height and spacing as the rows that replace them. */
export function ListSkeleton({ rows = 3 }: { rows?: number }) {
  const tc = useTranslations();
  return (
    <div className="flex flex-col gap-2" role="status" aria-busy="true" aria-label={tc("common.loading")}>
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="flex items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
          <Skeleton height={28} circle />
          <div className="flex flex-1 flex-col gap-2">
            <Skeleton height={10} width={`${60 - i * 8}%`} radius="xl" />
            <Skeleton height={8} width={`${35 + i * 6}%`} radius="xl" />
          </div>
        </div>
      ))}
    </div>
  );
}

/** A panel (or a card of one) while its data loads: shaped like a `Card`. */
export function PanelSkeleton({ rows = 3 }: { rows?: number }) {
  return (
    <section className="flex flex-col gap-4 rounded-2xl border border-line bg-bg p-4" aria-hidden="false">
      <div className="flex flex-col gap-2">
        <Skeleton height={14} width="30%" radius="xl" />
        <Skeleton height={10} width="55%" radius="xl" />
      </div>
      <ListSkeleton rows={rows} />
    </section>
  );
}
