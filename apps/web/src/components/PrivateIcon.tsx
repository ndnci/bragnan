import { IconGhost2, IconSpy } from "@tabler/icons-react";
import type { Private } from "@/lib/requestLimits";

/** The two ways of a private request (ADR-0118): with the memory, or without it. */
export function PrivateIcon({
  how,
  size = 16,
  className,
}: {
  how: Private;
  size?: number | string;
  className?: string;
}) {
  const Icon = how === "blank" ? IconGhost2 : IconSpy;
  return <Icon size={size} className={className} aria-hidden="true" />;
}
