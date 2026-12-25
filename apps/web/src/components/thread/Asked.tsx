"use client";

import { useTranslations } from "next-intl";

/** What the person asked, as their message in a thread. */
export function Asked({ question }: { question: string }) {
  const t = useTranslations("run");
  return (
    <div className="answer-asked">
      <span className="sr-only">{t("you")}: </span>
      <p className="m-0" dir="auto">
        {question}
      </p>
    </div>
  );
}
