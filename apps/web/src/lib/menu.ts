import {
  IconApps,
  IconBrain,
  IconCalendar,
  IconBulb,
  IconChartBar,
  IconChecklist,
  IconClockPlay,
  IconEye,
  IconFolder,
  IconHeartbeat,
  IconLock,
  IconServerCog,
  IconUserCircle,
  type Icon,
} from "@tabler/icons-react";
import type { PanelId } from "./store";

export interface MenuItem {
  id: PanelId;
  icon: Icon;
  /** Shown to administrators of the instance only. */
  admin?: true;
}

/**
 * Every place of the app, in order: the one list behind the menu around the sphere, the menu of
 * the avatar and the headers of the panels. The first item sits at 6 o'clock (spec §5).
 */
export const menuItems: MenuItem[] = [
  { id: "activity", icon: IconEye },
  { id: "files", icon: IconFolder },
  { id: "memory", icon: IconBrain },
  { id: "vault", icon: IconLock },
  { id: "tasks", icon: IconChecklist },
  { id: "calendar", icon: IconCalendar },
  { id: "automations", icon: IconClockPlay },
  { id: "stats", icon: IconChartBar },
  { id: "apps", icon: IconApps },
  { id: "skills", icon: IconBulb },
  { id: "health", icon: IconHeartbeat },
  { id: "account", icon: IconUserCircle },
  { id: "admin", icon: IconServerCog, admin: true },
];

/** The places this person can open. */
export function menuFor(user: { is_instance_admin: boolean } | null | undefined): MenuItem[] {
  return menuItems.filter((m) => !m.admin || user?.is_instance_admin);
}

/**
 * How far item `index` of `count` is from 6 o'clock, clockwise, in degrees. The menu opens like
 * the hand of a clock: every item leaves 6 o'clock together and stops at its own angle.
 */
export function orbitalAngle(index: number, count: number): number {
  return count > 0 ? (index * 360) / count : 0;
}

/** Position at `angle` on a circle of `radius`, in screen coordinates (y grows down). */
export function orbitalPosition(angle: number, radius: number): { x: number; y: number } {
  const a = (angle * Math.PI) / 180;
  return { x: -Math.sin(a) * radius, y: Math.cos(a) * radius };
}

/**
 * Whether `count` items of `item` pixels fit on a circle of `radius` without covering each other:
 * neighbours are a chord apart. When they do not, the menu is shown as a list.
 */
export function ringFits(radius: number, count: number, item: number): boolean {
  return count < 2 || 2 * radius * Math.sin(Math.PI / count) >= item;
}

interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** Room around the menu's buttons where a missed click does not close it (pixels). */
export const MISS_MARGIN = 40;

/** Whether a click landed on or just beside one of the boxes: a near miss, not a wish to leave. */
export function isNear(x: number, y: number, boxes: Box[], margin = MISS_MARGIN): boolean {
  return boxes.some((b) => {
    const dx = Math.max(b.left - x, 0, x - b.right);
    const dy = Math.max(b.top - y, 0, y - b.bottom);
    return Math.hypot(dx, dy) <= margin;
  });
}
