"use client";

import { Button, SegmentedControl, Switch } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useMediaQuery } from "@mantine/hooks";
import { SENSITIVITIES, USUAL_PHRASE, type Sensitivity } from "@bragnan/wake";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useForgetWakePhrase, useMe, useSetWakePhrase, useWakePhrase } from "@/lib/api";
import { inDesktopApp } from "@/lib/desktopApp";
import { choose, useWake } from "@/lib/wake";
import { canWake } from "@/lib/wakeEar";
import { confirmAction } from "../Confirm";
import { DisabledReason, GuideLink } from "../Explain";
import { Card, ListSkeleton, useNotify } from "../panels/ui";
import { WakeSetup } from "./WakeSetup";

/** My Bragnan → Voice: the person's phrase, and whether this device listens for it. */
export function WakeSettings() {
  const t = useTranslations("wake");
  const notify = useNotify();
  const user = useMe().data?.user.id;
  const { data } = useWakePhrase();
  const save = useSetWakePhrase();
  const forget = useForgetWakePhrase();
  const { chosen, state, trouble, again } = useWake();
  const [open, setOpen] = useState(false);
  const [can] = useState(canWake);
  const [app] = useState(inDesktopApp);
  const narrow = useMediaQuery("(max-width: 640px)") ?? false;
  if (!data) return <ListSkeleton rows={1} />;
  const kept = data.phrase ?? null;

  const remove = async () => {
    const ok = await confirmAction({ message: t("forgetConfirm"), confirmLabel: t("forget") });
    if (ok) forget.mutate(undefined, { onError: notify.error });
  };

  return (
    <Card id="wake-settings" title={t("title")} intro={t("intro", { phrase: kept?.phrase ?? USUAL_PHRASE })}>
      {!data.allowed ? (
        <Alert color="gray">{t("notAllowed")}</Alert>
      ) : !can ? (
        <Alert color="yellow">{t("trouble.unsupported")}</Alert>
      ) : !kept ? (
        <Button className="self-start" onClick={() => setOpen(true)}>
          {t("choose")}
        </Button>
      ) : (
        <>
          <p className="m-0 text-lg font-medium" data-testid="wake-phrase">
            {t("quoted", { phrase: kept.phrase })}
          </p>
          <DisabledReason reason={user ? null : t("trouble.failed")}>
            <Switch
              label={t("here")}
              description={t(app ? "hereHintApp" : "hereHint")}
              checked={chosen}
              disabled={!user}
              onChange={(e) => user && choose(user, e.currentTarget.checked)}
            />
          </DisabledReason>
          {chosen && state === "trouble" && trouble && (
            <Alert color="red" role="alert">
              <div className="flex flex-col items-start gap-2">
                {t(`trouble.${trouble}`)}
                <Button size="compact-sm" variant="default" onClick={again}>
                  {t("tryAgain")}
                </Button>
              </div>
            </Alert>
          )}
          <div className="flex flex-col gap-1.5">
            <p id="wake-sensitivity" className="m-0 text-sm font-medium">
              {t("sensitivity.label")}
            </p>
            <SegmentedControl
              aria-labelledby="wake-sensitivity"
              className="self-start max-sm:w-full"
              orientation={narrow ? "vertical" : "horizontal"}
              data={SENSITIVITIES.map((value) => ({ value, label: t(`sensitivity.${value}`) }))}
              value={kept.sensitivity}
              disabled={save.isPending}
              onChange={(v) =>
                save.mutate({ ...kept, sensitivity: v as Sensitivity }, { onError: notify.error })
              }
            />
            <p className="m-0 text-xs text-muted">{t(`sensitivity.${kept.sensitivity}Hint`)}</p>
          </div>
          <div className="flex flex-wrap gap-2">
            <Button variant="default" onClick={() => setOpen(true)}>
              {t("another")}
            </Button>
            <Button variant="subtle" color="red" loading={forget.isPending} onClick={() => void remove()}>
              {t("forget")}
            </Button>
          </div>
        </>
      )}
      <p className="m-0 text-xs text-muted">{t("privacy")}</p>
      <GuideLink page="docs/operations/voice#a-phrase-that-wakes-bragnan" />
      {open && <WakeSetup current={kept} onClose={() => setOpen(false)} />}
    </Card>
  );
}
