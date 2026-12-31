"use client";

import { Anchor, Button } from "@mantine/core";
import {
  IconBrandGithub,
  IconBuildingBank,
  IconChecks,
  IconCloud,
  IconDevices,
  IconExternalLink,
  IconFingerprint,
  IconId,
  IconKey,
  IconMail,
  IconUsersGroup,
  IconWebhook,
  type Icon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { confirmAction } from "@/components/Confirm";
import { CopyIcon } from "@/components/Copy";
import { Explained, InfoBadge } from "@/components/Explain";
import { useSettleFormerDomain, type DomainToChange, type InstanceDomains } from "@/lib/api";
import { CHAT_ICONS, OTHER_CHAT_ICON } from "@/lib/chatApps";
import { useRelativeTime } from "@/lib/time";
import { Card, useNotify } from "../ui";

/** What Bragnan has words for (ADR-0265); each chat app has its own name instead. */
const KNOWN = {
  passkeys_alone: IconFingerprint,
  passkeys: IconFingerprint,
  oidc: IconId,
  saml: IconId,
  scim: IconUsersGroup,
  google: IconCloud,
  microsoft: IconCloud,
  dropbox: IconCloud,
  github_sign_in: IconBrandGithub,
  github: IconBrandGithub,
  mail: IconMail,
  hooks: IconWebhook,
  banks: IconBuildingBank,
  programs: IconKey,
  devices: IconDevices,
} satisfies Record<string, Icon>;
type Known = keyof typeof KNOWN;
const isKnown = (what: string): what is Known => Object.hasOwn(KNOWN, what);

const GROUPS = ["administrator", "people", "itself"] as const;

/** Everything that knows the address of Bragnan, by who changes it, with the exact address to give. */
export function WhatChanges({
  list,
  domain,
  calls = false,
}: {
  list: DomainToChange[];
  domain: string;
  /** Says what still comes by another domain: once the change is made. */
  calls?: boolean;
}) {
  const t = useTranslations("domains.moves");
  return (
    <div className="flex flex-col gap-4">
      {GROUPS.map((by) => {
        const items = list.filter((i) => i.by === by);
        if (items.length === 0) return null;
        return (
          <section key={by} className="flex flex-col gap-2" aria-labelledby={`domain-moves-${by}`}>
            <h4 id={`domain-moves-${by}`} className="m-0 text-sm font-semibold">
              {t(`by.${by}`)}
            </h4>
            <ul className="m-0 flex list-none flex-col gap-2 p-0">
              {items.map((i) => (
                <Item key={i.what} item={i} domain={domain} calls={calls} />
              ))}
            </ul>
          </section>
        );
      })}
    </div>
  );
}

function Item({ item: i, domain, calls }: { item: DomainToChange; domain: string; calls: boolean }) {
  const t = useTranslations("domains.moves");
  const units = useTranslations("options.units");
  const ago = useRelativeTime();
  const chat = i.what.startsWith("chat_") ? i.what.slice("chat_".length) : null;
  const Mark = isKnown(i.what) ? KNOWN[i.what] : ((chat ? CHAT_ICONS[chat] : undefined) ?? OTHER_CHAT_ICON);
  const name = isKnown(i.what)
    ? t(`what.${i.what}.name`)
    : chat && units.has(`${chat}.name` as never)
      ? units(`${chat}.name` as never)
      : i.what;
  const text = isKnown(i.what)
    ? t(`what.${i.what}.text`, { count: i.count ?? 0 })
    : t(i.by === "itself" ? "chatItself" : "chat", { name });
  return (
    <li
      className="flex gap-3 rounded-xl border border-line bg-surface p-3"
      data-testid={`domain-move-${i.what}`}
    >
      <Mark size={18} className="mt-0.5 shrink-0 text-muted" aria-hidden="true" />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <b className="text-sm">{name}</b>
          {calls && i.called && i.called_at && (
            <InfoBadge
              size="sm"
              variant="light"
              color="yellow"
              info={t("calledInfo", { domain: i.called, when: ago(i.called_at) })}
            >
              {t("called")}
            </InfoBadge>
          )}
        </div>
        <p className="m-0 text-xs text-muted">{text}</p>
        {i.paths.map((p) => (
          <span key={p} className="flex min-w-0 items-center gap-1">
            <span className="font-mono text-xs break-all">{`https://${domain}${p}`}</span>
            <CopyIcon value={`https://${domain}${p}`} />
          </span>
        ))}
        {i.page && (
          <Anchor
            href={i.page}
            target="_blank"
            rel="noreferrer"
            size="xs"
            className="inline-flex w-fit items-center gap-1"
          >
            {t("openPage", { name })} <IconExternalLink size={12} aria-hidden="true" />
          </Anchor>
        )}
      </div>
    </li>
  );
}

/** After the change: what is left to change elsewhere, until an administrator says that it is done. */
export function FormerMainCard({ v }: { v: InstanceDomains }) {
  const t = useTranslations("domains.moves");
  const tips = useTranslations("tips");
  const notify = useNotify();
  const settle = useSettleFormerDomain();
  const former = v.former;
  if (!former) return null;
  const late = v.to_change.filter((i) => i.called_at);
  return (
    <Card
      id="domains-former"
      title={t("title", { domain: former.domain })}
      intro={t("intro", { domain: former.domain, main: v.main })}
      actions={
        <Explained info={tips("domain.settled")}>
          <Button
            size="xs"
            variant="default"
            leftSection={<IconChecks size={14} />}
            loading={settle.isPending}
            onClick={async () => {
              const ok = await confirmAction({
                title: t("settle.title"),
                message: late.length
                  ? t("settle.late", { count: late.length, domain: former.domain })
                  : t("settle.message", { domain: former.domain }),
                confirmLabel: t("settle.confirm"),
                danger: false,
              });
              if (ok)
                settle.mutate(former.id, {
                  onError: notify.error,
                  onSuccess: () => notify.saved(t("settle.done")),
                });
            }}
          >
            {t("settle.button")}
          </Button>
        </Explained>
      }
    >
      <WhatChanges list={v.to_change} domain={v.main} calls />
      <p className="m-0 text-xs text-muted">{t("keep", { domain: former.domain })}</p>
    </Card>
  );
}
