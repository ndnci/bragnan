"use client";

import { Button } from "@mantine/core";
import { useTranslations } from "next-intl";
import type { ActivityStep } from "@/lib/activityGraph";
import { useUi } from "@/lib/store";

type StepCode = NonNullable<ActivityStep["code"]>;

/** The request that asks Bragnan to turn a program into an app: the intro, then the code. */
export function makeAppRequest(code: StepCode, intro: string): string {
  const fence = "```";
  const language = code.language === "node" ? "javascript" : code.language;
  return `${intro}\n\n${fence}${language}\n${code.source}\n${fence}`;
}

/** The program a step ran (run_code), and a way to keep it as an app. */
export function StepCodeView({ code }: { code: StepCode }) {
  const t = useTranslations("activity.code");
  const draftRequest = useUi((s) => s.draftRequest);
  return (
    <details className="mt-1">
      <summary className="cursor-pointer text-xs text-muted">
        {t("show", { language: code.language })}
      </summary>
      <pre className="mt-2 max-h-80 overflow-auto rounded-xl border border-line bg-surface p-3 text-xs">
        <code>{code.source}</code>
      </pre>
      {code.truncated ? (
        <p className="m-0 mt-1 text-xs text-muted">{t("truncated")}</p>
      ) : (
        <Button
          size="compact-xs"
          variant="default"
          className="mt-2"
          onClick={() => draftRequest(makeAppRequest(code, t("request")))}
        >
          {t("makeApp")}
        </Button>
      )}
    </details>
  );
}
