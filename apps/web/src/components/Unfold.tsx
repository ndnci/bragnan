"use client";

import { Button, type ButtonProps } from "@mantine/core";
import { IconChevronDown } from "@tabler/icons-react";
import type { ReactNode } from "react";

/**
 * A button that shows or hides what is under it, and says which of the two it does now: filled once open, with
 * an arrow that points up. The only button that opens something in place (`lib/unfold.test.ts` checks).
 */
export function Unfold({
  open,
  onToggle,
  controls,
  size = "compact-xs",
  closed = "subtle",
  children,
  ...rest
}: Omit<ButtonProps, "variant" | "rightSection"> & {
  open: boolean;
  onToggle: () => void;
  /** The id of what it shows. */
  controls?: string;
  /** How it looks while closed. */
  closed?: "subtle" | "default";
  children: ReactNode;
}) {
  return (
    <Button
      {...rest}
      size={size}
      variant={open ? "light" : closed}
      aria-expanded={open}
      aria-controls={controls}
      onClick={onToggle}
      rightSection={
        <IconChevronDown
          size={14}
          aria-hidden="true"
          className={`transition-transform motion-reduce:transition-none ${open ? "rotate-180" : ""}`}
        />
      }
    >
      {children}
    </Button>
  );
}
