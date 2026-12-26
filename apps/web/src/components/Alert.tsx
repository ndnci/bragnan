"use client";

import { Alert as MantineAlert, type AlertProps, type ElementProps } from "@mantine/core";
import { IconAlertTriangle, IconCircleCheck, IconInfoCircle } from "@tabler/icons-react";

const MARKS: Record<string, typeof IconInfoCircle> = {
  red: IconAlertTriangle,
  orange: IconAlertTriangle,
  yellow: IconAlertTriangle,
  green: IconCircleCheck,
  teal: IconCircleCheck,
};

/**
 * The `Alert` of Mantine, always with a mark (AGENTS.md, Alerts): the one of its colour, or the `icon` it is given.
 * A colour alone says nothing to who does not see it. One sentence is a `Notice`.
 */
export function Alert({ icon, color, ...rest }: AlertProps & ElementProps<"div", keyof AlertProps>) {
  const Mark = MARKS[color ?? ""] ?? IconInfoCircle;
  return <MantineAlert color={color} icon={icon ?? <Mark size={16} aria-hidden="true" />} {...rest} />;
}
