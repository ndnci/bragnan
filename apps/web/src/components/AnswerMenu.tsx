"use client";

import { Button, Menu, Tooltip } from "@mantine/core";
import { IconChevronDown, type Icon } from "@tabler/icons-react";
import { useState } from "react";

/** One way to say yes: for how long, and what it covers. */
export interface Answer<T extends string> {
  value: T;
  icon: Icon;
  name: string;
  about: string;
}

/**
 * The arrow beside a button that says yes, in the same `Button.Group`: the other ways to say it, for longer. What the
 * assistant asks to do and the programs it writes are answered with the same one.
 */
export function AnswerMenu<T extends string>({
  label,
  answers,
  busy,
  onPick,
  testId,
  position = "bottom-end",
}: {
  label: string;
  answers: readonly Answer<T>[];
  /** An answer is on its way. */
  busy: boolean;
  onPick: (value: T) => void;
  testId: string;
  /** Where it opens: from the start when the buttons are at the start of the card, or it would leave it. */
  position?: "bottom-start" | "bottom-end";
}) {
  const [open, setOpen] = useState(false);
  return (
    <Menu position={position} withinPortal width={270} opened={open} onChange={setOpen}>
      <Tooltip label={label} disabled={open}>
        <Menu.Target>
          <Button
            size="compact-sm"
            radius="xl"
            px={6}
            disabled={busy}
            aria-label={label}
            style={{
              borderInlineStart: "1px solid color-mix(in srgb, var(--mantine-color-white) 45%, transparent)",
            }}
          >
            <IconChevronDown size={14} stroke={2} aria-hidden="true" />
          </Button>
        </Menu.Target>
      </Tooltip>
      <Menu.Dropdown data-testid={testId}>
        {answers.map(({ value, icon: Mark, name, about }) => (
          <Menu.Item
            key={value}
            leftSection={<Mark size={16} aria-hidden="true" />}
            onClick={() => onPick(value)}
          >
            <span className="flex flex-col" data-explained>
              <span>{name}</span>
              <span className="text-[11px] text-muted">{about}</span>
            </span>
          </Menu.Item>
        ))}
      </Menu.Dropdown>
    </Menu>
  );
}
