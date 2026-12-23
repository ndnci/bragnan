"use client";

import { CodeBlock } from "./CodeBlock";

/** The language of a program of the sandbox, as code is written in an answer. */
export const languageOf = (language: string) => (language === "node" ? "javascript" : language);

/** A program Bragnan wrote, whole, with its colours and a button to copy it. */
export function ProgramText({ text, language }: { text: string; language: string }) {
  return (
    <div className="markdown mt-2 text-xs [&_pre]:max-h-80 [&_pre]:overflow-auto">
      <CodeBlock text={text} lang={languageOf(language)} closed />
    </div>
  );
}
