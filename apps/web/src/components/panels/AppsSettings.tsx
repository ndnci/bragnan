"use client";

import { Button, NumberInput, Radio, Switch } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useAppInstallPolicy, useApps, useSetAppInstallPolicy } from "@/lib/api";
import { SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { AppAdmin } from "./apps/AppAdmin";
import { PythonAppsCard } from "./apps/PythonAppsCard";
import { Card, ListSkeleton, PanelSkeleton, useNotify } from "./ui";

/**
 * Administration, Apps (ADR-0065): who installs apps, who sends them to the catalog (ADR-0077), apps
 * written in Python, and the packages and blocks of this instance.
 */
export function AppsSettings() {
  const apps = useApps();
  return (
    <div className="flex flex-col gap-4">
      <InstallPolicyCard />
      <PublishPolicyCard />
      <PythonAppsCard />
      {apps.data ? <AppAdmin list={apps.data} /> : <PanelSkeleton rows={2} />}
    </div>
  );
}

function InstallPolicyCard() {
  const t = useTranslations("apps.policy");
  const notify = useNotify();
  const policy = useAppInstallPolicy(true);
  const save = useSetAppInstallPolicy();
  const [editing, setEditing] = useState(false);
  const p = policy.data;
  return (
    <Card id="apps-policy" title={t("title")} intro={t("intro")}>
      {!p ? (
        <ListSkeleton rows={1} />
      ) : (
        <div className="flex flex-col gap-3">
          <Switch
            color="accent"
            label={t("members")}
            description={t("membersHint")}
            checked={p.members_install}
            disabled={save.isPending}
            onChange={(e) =>
              save.mutate(
                { members_install: e.currentTarget.checked, member_limit: p.member_limit },
                { onSuccess: () => notify.saved(), onError: notify.error },
              )
            }
          />
          {p.members_install && (
            <div className="flex flex-wrap items-center gap-3">
              <span className="min-w-0 flex-1 text-sm">
                {t("used", { used: p.member_apps, limit: p.member_limit })}
              </span>
              <Button variant="default" size="compact-sm" onClick={() => setEditing(true)}>
                {t("change")}
              </Button>
            </div>
          )}
          <FormModal opened={editing} onClose={() => setEditing(false)} title={t("limitTitle")} size="md">
            <LimitForm
              initial={p.member_limit}
              onSave={(limit) =>
                save.mutate(
                  { members_install: p.members_install, member_limit: limit },
                  {
                    onSuccess: () => {
                      notify.saved();
                      setEditing(false);
                    },
                    onError: notify.error,
                  },
                )
              }
              busy={save.isPending}
              onCancel={() => setEditing(false)}
            />
          </FormModal>
        </div>
      )}
    </Card>
  );
}

const PUBLISHERS = ["admins", "everyone", "nobody"] as const;

/** Who may send apps written here to the public catalog, whose reviewers are people. */
function PublishPolicyCard() {
  const t = useTranslations("apps.publishing");
  const notify = useNotify();
  const policy = useAppInstallPolicy(true);
  const save = useSetAppInstallPolicy();
  const p = policy.data;
  return (
    <Card id="apps-publishing" title={t("title")} intro={t("intro")}>
      {!p ? (
        <ListSkeleton rows={1} />
      ) : (
        <div className="flex flex-col gap-3">
          <Radio.Group
            value={p.publishers}
            aria-label={t("title")}
            onChange={(publishers) =>
              save.mutate(
                { members_install: p.members_install, member_limit: p.member_limit, publishers },
                { onSuccess: () => notify.saved(), onError: notify.error },
              )
            }
          >
            <div className="flex flex-col gap-2.5">
              {PUBLISHERS.map((who) => (
                <Radio
                  key={who}
                  value={who}
                  color="accent"
                  disabled={save.isPending}
                  label={t(`${who}.label`)}
                  description={t(`${who}.hint`)}
                />
              ))}
            </div>
          </Radio.Group>
          <p className="m-0 text-xs text-muted">{t("quotas")}</p>
        </div>
      )}
    </Card>
  );
}

function LimitForm({
  initial,
  busy,
  onSave,
  onCancel,
}: {
  initial: number;
  busy: boolean;
  onSave: (limit: number) => void;
  onCancel: () => void;
}) {
  const t = useTranslations("apps.policy");
  const tc = useTranslations("common");
  const [limit, setLimit] = useState<number | string>(initial);
  const valid = typeof limit === "number" && Number.isInteger(limit) && limit >= 0 && limit <= 1000;
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        if (valid) onSave(limit);
      }}
    >
      <NumberInput
        data-autofocus
        label={t("limit")}
        description={t("limitHint")}
        min={0}
        max={1000}
        allowDecimal={false}
        value={limit}
        onChange={setLimit}
      />
      <FormActions onCancel={onCancel}>
        <SubmitButton disabled={!valid} reason={t("limitRange")} loading={busy}>
          {tc("save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
