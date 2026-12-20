"use client";

import type { Block } from "@bragnan/client";
import { readView } from "@bragnan/client/views";
import { useMemo, type ReactNode } from "react";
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
  if (read?.state === "writing") return <Waiting />;
  if (read?.state !== "ready") return instead;
  return <Shown name={read.view.name} data={read.view.data} instead={instead} />;
}
