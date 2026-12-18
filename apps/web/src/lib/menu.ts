import {
  IconApps,
  IconBrain,
  IconBulb,
  IconChartBar,
  IconChecklist,
  IconClockPlay,
  IconEye,
  IconFolder,
  IconHeartbeat,
  IconLock,
  IconSettings,
  type Icon,
} from "@tabler/icons-react";
import type { PanelId } from "./store";

/** Orbital menu, in order. The first item sits at 6 o'clock (spec §5). */
export const menuItems: { id: PanelId; icon: Icon }[] = [
  { id: "activity", icon: IconEye },
  { id: "files", icon: IconFolder },
  { id: "memory", icon: IconBrain },
  { id: "vault", icon: IconLock },
  { id: "tasks", icon: IconChecklist },
  { id: "automations", icon: IconClockPlay },
  { id: "stats", icon: IconChartBar },
  { id: "apps", icon: IconApps },
  { id: "skills", icon: IconBulb },
  { id: "health", icon: IconHeartbeat },
  { id: "settings", icon: IconSettings },
];

/**
 * Position of item `index` of `count` on a circle of `radius`, in screen coordinates (y grows down).
 * Angle π/2 points straight down, so index 0 is at 6 o'clock; items continue clockwise.
 */
export function orbitalPosition(index: number, count: number, radius: number): { x: number; y: number } {
  const angle = Math.PI / 2 + (index * 2 * Math.PI) / count;
  return { x: Math.cos(angle) * radius, y: Math.sin(angle) * radius };
}
