"use client";

import { Button, Switch } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconUsersGroup } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useCan } from "@/lib/access";
import { useInstallCount, useSaveInstanceSetting, type InstallCount } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { GuideLink } from "@/components/Explain";
import { Card, PanelSkeleton, useNotify } from "./ui";

/** Exactly what leaves, written as it is sent. */
function Sent({ count }: { count: InstallCount }) {
  const t = useTranslations("installCount");
  return (
    <div className="flex flex-col gap-1.5 text-sm">
      <p className="m-0">{t("sends")}</p>
      <pre
        className="m-0 whitespace-pre-wrap break-all rounded-xl border border-line bg-surface px-3 py-2 text-xs"
        role="group"
        aria-label={t("sends")}
      >
        {JSON.stringify(count.sends, null, 2)}
      </pre>
      <p className="m-0 text-xs text-muted">
        {count.address && t("to", { address: count.address })} {t("nothingElse")}
      </p>
      <p className="m-0 text-xs text-muted">{t("proof")}</p>
      <GuideLink page="docs/operations/install-count" />
    </div>
  );
}

function useAnswer() {
  const save = useSaveInstanceSetting();
  const notify = useNotify();
  const answer = (on: boolean) =>
    save.mutate(
      { unit: "install_count", values: { value: on ? "on" : "off" } },
      { onSuccess: () => notify.saved(), onError: notify.error },
    );
  return { answer, saving: save.isPending };
}

/** Administration → Updates: whether this installation is counted, and what that sends (ADR-0125). */
export function InstallCountCard() {
  const t = useTranslations("installCount");
  const unit = useTranslations("options.units.install_count");
  const tc = useTranslations();
  const format = useFormatter();
  const { data, error } = useInstallCount();
  const { answer, saving } = useAnswer();
  const last =
    data?.on &&
    (data.failed
      ? t(`failed.${data.failed === "refused" ? "refused" : "unreachable"}`)
      : data.sent_at
        ? t("lastSent", {
            time: format.dateTime(new Date(data.sent_at), { dateStyle: "medium", timeStyle: "short" }),
          })
        : t("soon"));
  return (
    <Card id="install-count" title={unit("name")} intro={unit("about")}>
      {error ? (
        <Alert color="red">{errorMessage(error, tc)}</Alert>
      ) : !data ? (
        <PanelSkeleton rows={2} />
      ) : (
        <>
          <Switch
            label={unit("value")}
            description={data.address ? undefined : t("notHere")}
            checked={data.address !== null && data.on === true}
            disabled={saving || !data.address}
            data-reason-shown // In its description.
            onChange={(e) => answer(e.currentTarget.checked)}
          />
          {data.address && <Sent count={data} />}
          {data.address && last && (
            <p className="m-0 text-xs text-muted" role="status">
              {last}
            </p>
          )}
        </>
      )}
    </Card>
  );
}

/** What the first-run assistant and Administration ask, until someone answers. */
export function InstallCountQuestion() {
  const t = useTranslations("installCount");
  const { data } = useInstallCount();
  const { answer, saving: busy } = useAnswer();
  if (!data?.address) return null;
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-sm">{t("why")}</p>
      <Sent count={data} />
      {data.on === null || data.on === undefined ? (
        <div className="flex flex-wrap gap-2">
          <Button size="sm" loading={busy} onClick={() => answer(true)}>
            {t("yes")}
          </Button>
          <Button size="sm" variant="default" disabled={busy} onClick={() => answer(false)}>
            {t("no")}
          </Button>
        </div>
      ) : (
        <p className="m-0 text-sm font-medium" role="status">
          {t(data.on ? "answeredYes" : "answeredNo")}
        </p>
      )}
    </div>
  );
}

/** Whether nobody has answered yet, for those who may. */
export function useUncounted(shown = true): boolean | undefined {
  const { data } = useInstallCount(useCan("server") && shown);
  return data && Boolean(data.address) && (data.on === null || data.on === undefined);
}

/** On top of Administration, on an instance that was there before the question. */
export function InstallCountAsk() {
  const t = useTranslations("installCount");
  if (!useUncounted()) return null;
  return (
    <Alert
      className="mb-4"
      variant="light"
      icon={<IconUsersGroup size={18} aria-hidden="true" />}
      title={t("ask")}
      data-testid="install-count-ask"
    >
      <InstallCountQuestion />
    </Alert>
  );
}
