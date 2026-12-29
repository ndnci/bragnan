"use client";

import { Button } from "@mantine/core";
import { useTranslations } from "next-intl";
import type { ActivityStep } from "@/lib/activityGraph";
import { useUi } from "@/lib/store";
import { languageOf, ProgramText } from "../../answer/ProgramText";
import { Explained } from "../../Explain";

type StepCode = NonNullable<ActivityStep["code"]>;

/** The request that asks Bragnan to turn a program into an app: the intro, then the code. */
export function makeAppRequest(code: StepCode, intro: string): string {
  const fence = "```";
  return `${intro}\n\n${fence}${languageOf(code.language)}\n${code.source}\n${fence}`;
}

/** The program a step ran (run_code), and a way to keep it as an app. */
export function StepCodeView({ code }: { code: StepCode }) {
  const tips = useTranslations("tips");
  const t = useTranslations("activity.code");
  const draftRequest = useUi((s) => s.draftRequest);
  return (
    <details className="mt-1">
      <summary className="cursor-pointer text-xs text-muted">
        {t("show", { language: code.language })}
      </summary>
      <ProgramText text={code.source} language={code.language} />
      {code.truncated ? (
        <p className="m-0 mt-1 text-xs text-muted">{t("truncated")}</p>
      ) : (
        <Explained info={tips("makeApp")}>
          <Button
            size="compact-xs"
            variant="default"
            className="mt-2"
            onClick={() => draftRequest(makeAppRequest(code, t("request")))}
          >
            {t("makeApp")}
          </Button>
        </Explained>
      )}
    </details>
  );
}
