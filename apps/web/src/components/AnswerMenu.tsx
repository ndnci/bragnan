"use client";

import { Button, Menu, Tooltip } from "@mantine/core";
import { IconChevronDown, type Icon } from "@tabler/icons-react";
import { useState } from "react";

/** One way to say yes: for how long, and what it covers. */
export interface Answer<T extends string> {
  value: T;
  icon: Icon;
  name: string;
  about?: string;
  /** It cannot be chosen here: `about` says why. */
  disabled?: boolean;
}

/**
 * The arrow beside a button that says yes, in the same `Button.Group`: the other ways to say it, for longer. What the
 * assistant asks to do and the programs it writes are answered with the same one.
 */
export function AnswerMenu<T extends string>({
  label,
  answers,
  wider,
  busy,
  onPick,
  testId,
  position = "bottom-end",
}: {
  label: string;
  answers: readonly Answer<T>[];
  /** Those that cover more than what is asked, apart, each group under what it covers. */
  wider?: readonly { title: string; about?: string; answers: readonly Answer<T>[] }[];
  /** An answer is on its way. */
  busy: boolean;
  onPick: (value: T) => void;
  testId: string;
  /** Where it opens: from the start when the buttons are at the start of the card, or it would leave it. */
  position?: "bottom-start" | "bottom-end";
}) {
  const [open, setOpen] = useState(false);
  const item = ({ value, icon: Mark, name, about, disabled }: Answer<T>) => (
    <Menu.Item
      key={value}
      disabled={disabled}
      data-reason-shown
      leftSection={<Mark size={16} aria-hidden="true" />}
      onClick={() => onPick(value)}
    >
      <span className="flex flex-col" data-explained>
        <span>{name}</span>
        {about && <span className="text-[11px] text-muted">{about}</span>}
      </span>
    </Menu.Item>
  );
  return (
    <Menu
      position={position}
      withinPortal
      width={270}
      opened={open}
      onChange={setOpen}
      // Never past the edge of the window: it scrolls instead.
      middlewares={{
        size: {
          padding: 8,
          apply: ({ availableHeight, elements }) => {
            elements.floating.style.maxHeight = `${Math.max(160, availableHeight)}px`;
          },
        },
      }}
    >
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
      <Menu.Dropdown data-testid={testId} className="overflow-y-auto">
        {answers.map(item)}
        {wider?.map((group) => (
          <div key={group.title} role="group" aria-label={group.title}>
            <Menu.Divider />
            <Menu.Label className="flex flex-col">
              <span className="[overflow-wrap:anywhere]">{group.title}</span>
              {group.about && <span className="text-[11px] font-normal">{group.about}</span>}
            </Menu.Label>
            {group.answers.map(item)}
          </div>
        ))}
      </Menu.Dropdown>
    </Menu>
  );
}
