"use client";

import { useEffect, useId, useRef, type ReactNode } from "react";
import { CopyIcon } from "./Copy";

/** What the first characters of a line say of it, as the installer and the scripts of the server write them. */
const kinds = [
  [/^\s*✓/, "ok"],
  [/^\s*(!|warning:)/i, "warn"],
  [/^\s*(✗|error:)/i, "bad"],
  [/^==>/, "part"],
] as const;

/** The kind of a line of a program, for its colour: none for an ordinary one. */
export const kindOf = (line: string) => kinds.find(([mark]) => mark.test(line))?.[1];

/**
 * What a program printed, as a terminal shows it: dark in both themes, so that nobody takes it for words of
 * Bragnan. It stays on the last line while the program goes on, unless the person went up to read.
 */
export function Terminal({
  title,
  text,
  tall,
}: {
  /** Whose words these are. */
  title: ReactNode;
  text: string;
  tall?: boolean;
}) {
  const name = useId();
  const box = useRef<HTMLPreElement>(null);
  const follows = useRef(true);
  const shown = text.trimEnd();

  useEffect(() => {
    if (box.current && follows.current) box.current.scrollTop = box.current.scrollHeight;
  }, [shown]);

  return (
    <figure className="terminal" data-testid="terminal">
      <figcaption className="terminal-head">
        <span id={name} className="min-w-0 truncate">
          {title}
        </span>
        <CopyIcon value={shown} />
      </figcaption>
      <pre
        ref={box}
        // The keyboard goes into it to read: whoever listens to the page is told what it is.
        role="region"
        aria-labelledby={name}
        tabIndex={0}
        dir="ltr"
        // Read line by line as they come, it would never let anything else be heard.
        aria-live="off"
        className={tall ? "max-h-[60vh]" : "max-h-56"}
        onScroll={({ currentTarget: at }) => {
          follows.current = at.scrollHeight - at.scrollTop - at.clientHeight < 24;
        }}
      >
        {shown.split("\n").map((line, i) => (
          <span key={i} data-kind={kindOf(line)}>
            {line}
            {"\n"}
          </span>
        ))}
      </pre>
    </figure>
  );
}
