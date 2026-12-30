"use client";

import {
  Popover as MantinePopover,
  type PopoverDropdownProps,
  type PopoverProps as MantinePopoverProps,
} from "@mantine/core";
import { createContext, useContext, useRef } from "react";

const Inside = createContext<() => void>(() => {});

/**
 * Mantine's, where pressing a menu or a list that something inside opened is not pressing outside. Those are drawn at
 * the end of the page, so Mantine closes the popover as soon as the pointer goes down: the menu went away with it
 * before the click, and the choice was lost unless the click was very short.
 *
 * Whether it is open is always given by who shows it: Mantine's opens at a press of its target only when nothing says so.
 */
export function Popover({
  opened,
  onChange,
  ...rest
}: Omit<MantinePopoverProps, "opened" | "defaultOpened" | "onChange"> & {
  opened: boolean;
  onChange: (opened: boolean) => void;
}) {
  const inside = useRef(false);
  // React tells what is drawn inside, wherever it is on the page, before the page itself hears of the press.
  const press = () => {
    inside.current = true;
    setTimeout(() => {
      inside.current = false;
    });
  };
  const change = (opens: boolean) => {
    if (opens || !inside.current) onChange(opens);
  };
  return (
    <Inside value={press}>
      <MantinePopover {...rest} opened={opened} onChange={change} />
    </Inside>
  );
}

function Dropdown(props: PopoverDropdownProps) {
  const press = useContext(Inside);
  return <MantinePopover.Dropdown {...props} onMouseDownCapture={press} onTouchStartCapture={press} />;
}

Popover.Target = MantinePopover.Target;
Popover.Dropdown = Dropdown;
