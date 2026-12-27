"use client";

import { useContext, type ReactNode } from "react";
import { routeOf } from "@/lib/routes";
import { useUi } from "@/lib/store";
import { Outside } from "./answer/outside";

/** A link to a screen of the app: it opens here, or in a tab of its own as any link does. */
export function AppLink({
  href,
  className,
  onFollow,
  children,
}: {
  href: string;
  className?: string;
  /** Before the screen opens here: closes what the link is in. */
  onFollow?: () => void;
  children: ReactNode;
}) {
  const go = useUi((s) => s.go);
  // The screens of the account are not those of who reads a shared answer.
  if (useContext(Outside)) return children;
  return (
    <a
      href={href}
      className={className}
      onClick={(e) => {
        const route = routeOf(href);
        if (!route || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
        e.preventDefault();
        onFollow?.();
        go(route);
      }}
    >
      {children}
    </a>
  );
}
