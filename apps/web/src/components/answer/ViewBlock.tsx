"use client";

import type { Block } from "@bragnan/client";
import { readView } from "@bragnan/client/views";
import { useMemo, type ReactNode } from "react";
import { WrittenAs } from "./context";
import { LiveView } from "./LiveView";
import { Shown, Waiting } from "./views";

/** A view of an answer: drawn, being written, or, when it is not one, the code it was written as. */
export function ViewBlock({
  block,
  instead,
}: {
  block: Extract<Block, { kind: "code" }>;
  instead: ReactNode;
}) {
  const { lang, text, closed } = block;
  // The same text gives the same view: a slider that moves does not read it again.
  const read = useMemo(() => readView({ kind: "code", lang, text, closed }), [lang, text, closed]);
  const here = useMemo(
    () => (read?.state === "ready" ? { name: read.view.name, body: text, readAt: null } : null),
    [read, text],
  );
  if (read?.state === "writing") return <Waiting />;
  if (read?.state === "live")
    return <LiveView name={read.name} body={text} title={read.title} api={read.api} instead={instead} />;
  if (read?.state !== "ready") return instead;
  return (
    <WrittenAs.Provider value={here}>
      <Shown name={read.view.name} data={read.view.data} instead={instead} />
    </WrittenAs.Provider>
  );
}
