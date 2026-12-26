"use client";

import { Alert } from "@mantine/core";
import { IconAlertTriangle, IconCircleCheck } from "@tabler/icons-react";
import type { ReactNode } from "react";

const COLORS = { danger: "red", warn: "yellow", ok: "green" } as const;

/**
 * One sentence saying what went wrong, needs care or went well, in the `Alert` of Mantine with its colour and its
 * mark (AGENTS.md, Alerts); the phone app has the same in `ui/kit.tsx`.
 *
 * `role`: `alert` for what just happened, read at once by a screen reader; `status` for what changes by itself;
 * `note` for what stays there.
 */
export function Notice({
  tone = "danger",
  role = "note",
  className,
  children,
  ...rest
}: {
  tone?: keyof typeof COLORS;
  role?: "alert" | "status" | "note";
  className?: string;
  children: ReactNode;
  "data-testid"?: string;
}) {
  const Mark = tone === "ok" ? IconCircleCheck : IconAlertTriangle;
  return (
    <Alert
      color={COLORS[tone]}
      variant="light"
      role={role}
      p="xs"
      className={className}
      icon={<Mark size={16} aria-hidden="true" />}
      {...rest}
    >
      {children}
    </Alert>
  );
}
