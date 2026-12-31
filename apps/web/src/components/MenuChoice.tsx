import type { ReactNode } from "react";
import { Checkbox, Menu } from "@mantine/core";
import { IconCheck } from "@tabler/icons-react";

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
  const mark = box ? <Checkbox.Indicator size="xs" checked={on} aria-hidden="true" /> : leftSection;
  const line = {
    checked: on,
    disabled,
    closeMenuOnClick: true,
    rightSection: on && !box ? <IconCheck size={14} aria-hidden="true" /> : undefined,
    onClick,
    "data-reason-shown": true, // Said by who writes the line.
    // The mark of Mantine is another one for each kind, and leaves an empty place before those that are off.
    styles: {
      itemIndicator: { display: "none" },
      itemLabel: { display: "flex", alignItems: "center" },
    },
    children: (
      <>
        {mark && (
          <span className={`mantine-Menu-itemSection ${Menu.Item.classes.itemSection}`} data-position="left">
            {mark}
          </span>
        )}
        <span className="min-w-0 flex-1">{children}</span>
      </>
    ),
  };
  return one ? <Menu.RadioItem value="" {...line} /> : <Menu.CheckboxItem {...line} />;
}
