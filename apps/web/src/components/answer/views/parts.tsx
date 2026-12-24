"use client";

import { parseInline } from "@bragnan/client";
import { CHART_COLORS } from "@bragnan/client/chart";
import type { Tone } from "@bragnan/client/views";
import { createContext, useContext, type ReactNode } from "react";
import { Markdown, Words } from "../../Markdown";

export { useAnswer, useWrite } from "../context";

/** One line of text: its marks, and its formulas with the values of now. */
export function Line({ children }: { children: string }) {
  return <Words content={parseInline(children, { app: true })} />;
}

/** Several lines: Markdown, where other views may be. */
export function Prose({ children, muted = false }: { children: string; muted?: boolean }) {
  return <Markdown views source={children} className={muted ? "text-sm text-muted" : undefined} />;
}

/** What acts on the whole view around, whichever it is: how a live one is kept up to date. */
export const FrameActions = createContext<ReactNode>(null);

/** The place of a view in the answer, under its title, with what acts on it at the end of the line. */
export function Frame({
  title,
  actions,
  bare = false,
  children,
}: {
  title?: string;
  actions?: ReactNode;
  /** Without a border: what is inside has its own. */
  bare?: boolean;
  children: ReactNode;
}) {
  const around = useContext(FrameActions);
  return (
    <section className={bare ? "view" : "view view-framed"}>
      {(title || actions || around) && (
        <div className="view-head">
          <h4 className="m-0 min-w-0 flex-1 text-sm font-semibold [overflow-wrap:anywhere]">
            {title && <Line>{title}</Line>}
          </h4>
          {(actions || around) && (
            <div className="flex shrink-0 items-center gap-1">
              {actions}
              {around}
            </div>
          )}
        </div>
      )}
      {/* A view inside this one has its own. */}
      <FrameActions.Provider value={null}>{children}</FrameActions.Provider>
    </section>
  );
}

/** The ink of a tone; a word or an icon says the same thing beside it. */
export const toneInk: Record<Tone, string> = {
  info: "var(--accent)",
  good: "var(--ok)",
  warning: "var(--warn)",
  danger: "var(--danger)",
  neutral: "var(--muted)",
};

/** A word in its tone: "Best value", "Friday". */
export function Tag({ tone = "info", children }: { tone?: Tone; children: ReactNode }) {
  return (
    <span className="view-tag" style={{ color: toneInk[tone] }}>
      {children}
    </span>
  );
}

/** The colours of a chart, in their order (`views.css`). */
export const chartColor = (i: number) => `var(--chart-${(i % CHART_COLORS) + 1})`;
