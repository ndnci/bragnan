"use client";

import { useTranslations } from "next-intl";
import { useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import type { Named } from "@bragnan/client/commands";

/** What a message that begins with a slash can do, as the composer has it now. */
export interface Command extends Named {
  about: string;
  icon: ReactNode;
  /** Why it cannot be used now. */
  off?: string | null;
  /** What it does. "files" opens the list of files, whose field only an event may touch. */
  run: (() => void) | "files";
}

export const COMMANDS_ID = "composer-commands";
export const commandId = (command: Command) => `composer-command-${command.words.replace(" ", "-")}`;

/** Around the list: its line about the keys, and what is left between it, the message and the edge of the screen. */
const AROUND = 52;
/** With this much room above, it does not go under. */
const ENOUGH = 300;

/** The commands that fit what is written, above the message, or under it when it is at the top of the screen. The keyboard stays in the message, which moves `current`. */
export function CommandMenu({
  commands,
  current,
  onPoint,
  onPick,
}: {
  commands: Command[];
  current: Command | undefined;
  onPoint: (command: Command) => void;
  onPick: (command: Command) => void;
}) {
  const t = useTranslations("commands");
  const list = useRef<HTMLUListElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const place = () => {
      const message = menu.current?.parentElement?.getBoundingClientRect();
      if (!message || !menu.current || !list.current) return;
      const [above, under] = [message.top, window.innerHeight - message.bottom];
      const goesUnder = above < ENOUGH && under > above;
      menu.current.toggleAttribute("data-under", goesUnder);
      list.current.style.maxHeight = `min(348px, 42dvh, ${Math.max(120, (goesUnder ? under : above) - AROUND)}px)`;
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, []);
  const words = current?.words;
  useEffect(() => {
    list.current?.querySelector("[aria-selected=true]")?.scrollIntoView({ block: "nearest" });
  }, [words]);
  return (
    <div
      ref={menu}
      data-testid="command-menu"
      className="absolute inset-x-0 bottom-[calc(100%+8px)] z-10 data-under:bottom-auto data-under:top-[calc(100%+8px)] overflow-hidden rounded-[18px] border border-line bg-surface shadow-[var(--shadow)]"
    >
      <ul
        ref={list}
        id={COMMANDS_ID}
        role="listbox"
        aria-label={t("label")}
        className="m-0 list-none overflow-y-auto overscroll-contain p-1.5"
      >
        {commands.map((command) => (
          <li
            key={command.words}
            id={commandId(command)}
            role="option"
            aria-selected={command === current}
            aria-disabled={command.off ? true : undefined}
            // Pressing one must not take the cursor out of the message.
            onMouseDown={(e) => e.preventDefault()}
            onPointerMove={() => command !== current && onPoint(command)}
            onClick={() => onPick(command)}
            className={`flex items-center gap-3 rounded-xl px-2.5 py-2 ${
              command === current ? "bg-[color-mix(in_srgb,var(--accent)_14%,transparent)]" : ""
            } ${command.off ? "cursor-default" : "cursor-pointer"}`}
          >
            <span
              className={`grid size-9 shrink-0 place-items-center rounded-[10px] bg-[color-mix(in_srgb,var(--accent)_12%,transparent)] ${
                command.off ? "text-muted" : "text-accent"
              }`}
            >
              {command.icon}
            </span>
            <span className="flex min-w-0 flex-1 flex-col">
              <span className={`truncate text-sm font-medium ${command.off ? "text-muted" : "text-ink"}`}>
                {command.title}
              </span>
              <span className="line-clamp-2 text-xs text-muted">{command.off ?? command.about}</span>
            </span>
            <span dir="ltr" className="shrink-0 font-mono text-xs text-muted max-sm:hidden">
              /{command.words}
            </span>
          </li>
        ))}
      </ul>
      <p className="m-0 border-0 border-t border-solid border-line px-4 py-1.5 text-[11px] text-muted max-sm:hidden low:hidden">
        {t("keys")}
      </p>
    </div>
  );
}
