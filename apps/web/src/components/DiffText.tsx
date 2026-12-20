"use client";

import "./DiffText.css";
import { diffLines } from "@bragnan/client/diff";
import { useTranslations } from "next-intl";

/** What changed between two texts, line by line. */
export function DiffText({ label, before, after }: { label: string; before: string; after: string }) {
  const t = useTranslations("views");
  const said = { same: "", added: `${t("added")}: `, removed: `${t("removed")}: ` };
  return (
    <div className="diff-text" tabIndex={0} role="group" aria-label={label}>
      {diffLines(before, after).map((line, i) => (
        <div key={i} data-kind={line.kind}>
          <span aria-hidden="true">{{ same: " ", added: "+", removed: "−" }[line.kind]}</span>
          <span className="sr-only">{said[line.kind]}</span>
          <span dir="auto">{line.text || " "}</span>
        </div>
      ))}
    </div>
  );
}
