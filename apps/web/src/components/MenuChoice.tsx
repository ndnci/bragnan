import type { ComponentProps, ReactNode } from "react";
import { Checkbox, Menu } from "@mantine/core";
import { IconCheck } from "@tabler/icons-react";

// The item of Mantine says "menuitem" whatever it is given, and then nobody hears which one is chosen.
type Line = ComponentProps<"button">;
const One = ({ "aria-checked": on, ...props }: Line) => (
  <button type="button" {...props} role="menuitemradio" aria-checked={on} />
);
const Any = ({ "aria-checked": on, ...props }: Line) => (
  <button type="button" {...props} role="menuitemcheckbox" aria-checked={on} />
);

/**
 * A line of a menu that is chosen or not: one among several (`one`), or on and off by itself. In a list where most are
 * chosen, each has its box (`box`).
 */
export function MenuChoice({
  one = false,
  box = false,
  on,
  leftSection,
  disabled,
  onClick,
  children,
}: {
  one?: boolean;
  box?: boolean;
  on: boolean;
  leftSection?: ReactNode;
  disabled?: boolean;
  /** Why it is off is in its own words. */
  "data-reason-shown"?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <Menu.Item
      component={one ? One : Any}
      aria-checked={on}
      disabled={disabled}
      data-reason-shown // Said by who writes the line.
      leftSection={box ? <Checkbox.Indicator size="xs" checked={on} aria-hidden="true" /> : leftSection}
      rightSection={on && !box ? <IconCheck size={14} aria-hidden="true" /> : undefined}
      onClick={onClick}
    >
      {children}
    </Menu.Item>
  );
}
