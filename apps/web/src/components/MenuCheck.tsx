import { Menu, type MenuCheckboxItemProps } from "@mantine/core";
import type { ReactNode } from "react";

/**
 * An item of a menu that is on or off, and says so to a screen reader: the plain item keeps the role of its own that
 * Mantine gives it, whatever it is asked. How it shows that it is on is up to what it holds.
 */
export function MenuCheck({
  icon,
  children,
  ...item
}: Omit<MenuCheckboxItemProps, "styles"> & {
  icon?: ReactNode;
  "data-testid"?: string;
  "data-reason-shown"?: boolean;
}) {
  return (
    <Menu.CheckboxItem
      {...item}
      styles={{ itemIndicator: { display: "none" }, itemLabel: { display: "flex", alignItems: "inherit" } }}
    >
      {icon && (
        <span className={`mantine-Menu-itemSection ${Menu.Item.classes.itemSection}`} data-position="left">
          {icon}
        </span>
      )}
      {children}
    </Menu.CheckboxItem>
  );
}
