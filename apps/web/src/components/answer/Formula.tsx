"use client";

import { useEffect, useRef, useState } from "react";

/**
 * A formula written in TeX, drawn by the browser itself (MathML). Until it is, or when it is not
 * one we can read, the formula shows as it was written.
 */
export function Formula({ text, block = false }: { text: string; block?: boolean }) {
  const place = useRef<HTMLSpanElement>(null);
  const [drawn, setDrawn] = useState<string | null>(null);

  useEffect(() => {
    let here = true;
    void import("./mathml").then(
      ({ default: temml }) => {
        if (!here || !place.current) return;
        try {
          // No `trust`: a formula cannot link, load or style anything.
          temml.render(text, place.current, { displayMode: block, throwOnError: true, maxSize: [20, 500] });
          setDrawn(text);
        } catch {
          setDrawn(null);
        }
      },
      () => undefined,
    );
    return () => {
      here = false;
    };
  }, [text, block]);

  const shown = drawn === text;
  return (
    <span className={block ? "markdown-math" : undefined} dir="ltr">
      <span ref={place} hidden={!shown} />
      {!shown && <code>{text}</code>}
    </span>
  );
}
