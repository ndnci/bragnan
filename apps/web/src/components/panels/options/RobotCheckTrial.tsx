"use client";

import { Button } from "@mantine/core";
import { IconCircleCheck } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCallback, useState } from "react";
import { Alert } from "@/components/Alert";
import type { InstanceSetting } from "@/lib/api";
import { useTryRobotCheck } from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { isOutside, type OutsideCheckId } from "@/lib/robotCheck";
import { OutsideCheck } from "../../OutsideCheck";

/** Whether this setting has to work here before it is saved: a key for another address would keep everybody out. */
export const needsTrial = (setting: InstanceSetting, draft: Record<string, string>) =>
  setting.id === "robot_check" && isOutside(draft.service);

/**
 * The check of an outside service, passed once in this window with what is typed, before it is on for everyone
 * (ADR-0278). Changing a key asks for it again: the caller gives it another `key`.
 */
export function RobotCheckTrial({
  service,
  siteKey,
  values,
  ready,
  onPassed,
}: {
  service: OutsideCheckId;
  siteKey: string;
  values: Record<string, string | null>;
  /** Both keys are there. */
  ready: boolean;
  onPassed: () => void;
}) {
  const t = useTranslations("robotCheck");
  const tc = useTranslations();
  const te = useTranslations("options.errors");
  const tryIt = useTryRobotCheck();
  const [round, setRound] = useState(0);
  const [failed, setFailed] = useState(false);
  const { mutate } = tryIt;
  const answered = useCallback(
    (answer: string | null) => {
      if (answer) mutate({ values, answer }, { onSuccess: onPassed });
    },
    [mutate, values, onPassed],
  );
  const broken = useCallback(() => setFailed(true), []);
  const again = () => {
    setFailed(false);
    tryIt.reset();
    setRound((r) => r + 1);
  };
  const refused = fieldErrors(tryIt.error, tc);
  const why = tryIt.error
    ? refused.secret
      ? t("trialSecret")
      : refused.setting
        ? te("unreachable")
        : (refused.check ?? Object.values(refused)[0] ?? t("trialRefused"))
    : failed
      ? t("trialKey")
      : null;
  return (
    <section
      className="flex flex-col gap-2 rounded-xl border border-line bg-surface p-3"
      aria-label={t("trialTitle")}
    >
      <b className="text-[13px] font-medium">{t("trialTitle")}</b>
      <p className="m-0 text-xs text-muted">{t("trialWhy")}</p>
      {!ready ? (
        <p className="m-0 text-[13px]">{t("trialKeys")}</p>
      ) : tryIt.isSuccess ? (
        <p className="m-0 flex items-center gap-2 text-[13px] text-ok" role="status">
          <IconCircleCheck size={18} aria-hidden="true" />
          {t("trialPassed")}
        </p>
      ) : why ? (
        <Alert color="red" variant="light">
          <div className="flex flex-col items-start gap-2">
            {why}
            <Button size="xs" variant="default" onClick={again}>
              {tc("common.retry")}
            </Button>
          </div>
        </Alert>
      ) : (
        <OutsideCheck
          key={round}
          service={service}
          siteKey={siteKey}
          onAnswer={answered}
          onFailed={broken}
        />
      )}
    </section>
  );
}
