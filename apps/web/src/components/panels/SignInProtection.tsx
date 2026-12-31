"use client";

import type { Schemas } from "@bragnan/sdk";
import { Button } from "@mantine/core";
import { IconDevices, IconLockAccess, IconUser, IconWorld } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useLetSignIn, useSignInProtection } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { isOutside } from "@/lib/robotCheck";
import { useUi } from "@/lib/store";
import { Explained, GuideLink } from "../Explain";
import { Notice } from "../Notice";
import { OptionCard } from "./OptionsSettings";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

const KINDS = { address: IconWorld, account: IconUser, known_device: IconDevices } as const;

/**
 * Administration → Members → Sign-in security (ADR-0278): how many wrong passwords are accepted, the check against
 * robots, and who waits now.
 */
export function SignInProtectionSettings() {
  return (
    <div className="flex flex-col gap-4">
      <OptionCard id="signInProtection" />
      <Now />
    </div>
  );
}

function Now() {
  const t = useTranslations("signInProtection");
  const tu = useTranslations("options.units.robot_check");
  const tc = useTranslations();
  const { data, error, refetch } = useSignInProtection();
  const go = useUi((s) => s.go);
  return (
    <Card
      id="sign-in-held"
      title={t("heldTitle")}
      intro={t("heldIntro")}
      actions={<GuideLink page="docs/operations/sign-in-security" />}
    >
      {error ? (
        <div className="flex items-center gap-3 text-sm">
          {errorMessage(error, tc)}
          <Button size="xs" variant="default" onClick={() => refetch()}>
            {tc("common.retry")}
          </Button>
        </div>
      ) : !data ? (
        <ListSkeleton rows={2} />
      ) : (
        <>
          {data.trouble && isOutside(data.check) && (
            <Notice tone="warn">
              {t(data.trouble === "key" ? "troubleKey" : "troubleSilent", {
                service: tu(`service_${data.check}`),
              })}
            </Notice>
          )}
          {data.held.some((h) => h.private) && <Notice tone="warn">{t("sharedAddress")}</Notice>}
          {data.held.length === 0 ? (
            <Empty>{t("nobody")}</Empty>
          ) : (
            <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("heldTitle")}>
              {data.held.map((h) => (
                <Held key={h.id} held={h} />
              ))}
            </ul>
          )}
          <p className="m-0 text-[13px] text-muted">
            {t("refused", { count: data.refused, addresses: data.refused_from })}
          </p>
          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-3">
            <p className="m-0 min-w-0 flex-[1_1_240px] text-[13px]">
              {t("secondStep", { count: data.with_second_step, people: data.people })}
            </p>
            {data.with_second_step < data.people && (
              <Button
                size="xs"
                variant="default"
                leftSection={<IconLockAccess size={14} aria-hidden="true" />}
                onClick={() => go({ panel: "admin", section: "members" })}
              >
                {t("openMembers")}
              </Button>
            )}
          </div>
        </>
      )}
    </Card>
  );
}

function Held({ held: h }: { held: Schemas["HeldBack"] }) {
  const t = useTranslations("signInProtection");
  const tc = useTranslations();
  const letIn = useLetSignIn();
  const notify = useNotify();
  const KindIcon = KINDS[h.kind];
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <KindIcon size={20} className="shrink-0 text-accent" aria-hidden="true" />
      <div className="min-w-0 flex-[1_1_200px]">
        <b className="block text-[13px] font-medium [overflow-wrap:anywhere]">{h.name}</b>
        <small className="block text-[11px] text-muted">
          {t(`kinds.${h.kind}`)} {t("left", { minutes: Math.ceil(h.seconds / 60) })}
        </small>
      </div>
      <Explained info={tc("tips.letSignIn")}>
        <Button
          size="xs"
          variant="default"
          loading={letIn.isPending}
          aria-label={`${t("letIn")}: ${h.name}`}
          onClick={() => letIn.mutate(h.id, { onError: (e) => notify.warn(errorMessage(e, tc)) })}
        >
          {t("letIn")}
        </Button>
      </Explained>
    </li>
  );
}
