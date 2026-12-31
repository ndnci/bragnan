"use client";

import { useLayoutEffect, useRef } from "react";
import { endsOf } from "@/lib/followEnd";

/**
 * What is being said, as it is understood: the last words stay in sight, unless the person goes back up
 * to read the first ones.
 */
export function LiveWords({ written, interim }: { written: string; interim: string }) {
  const box = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  useLayoutEffect(() => {
    const el = box.current;
    if (el && following.current) el.scrollTop = el.scrollHeight;
  }, [written, interim]);
  return (
    <div
      ref={box}
      data-testid="voice-words"
      // Only a movement of the box says it: words that arrive do not move it.
      onScroll={(e) => (following.current = !endsOf(e.currentTarget).below)}
      className="max-h-[min(11rem,30dvh)] w-full max-w-[480px] overflow-y-auto overscroll-contain rounded-2xl border border-line bg-surface px-4 py-2.5 text-sm whitespace-pre-wrap"
    >
      {written && `${written} `}
      <span className="text-muted">{interim}</span>
    </div>
  );
}
