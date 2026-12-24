"use client";

import { Alert, Button, Progress } from "@mantine/core";
import {
  IconArrowUp,
  IconCreditCard,
  IconExternalLink,
  IconInfoCircle,
  IconRefresh,
  IconWallet,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { useInstanceSubscription, type HostedSubscription, type InstanceSubscription } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { InfoBadge } from "../Explain";
import { formatBytes } from "./files/format";
import { Card, PanelSkeleton } from "./ui";

type Price = HostedSubscription["price"];
type Limits = HostedSubscription["limits"];

const colors: Record<HostedSubscription["status"], string> = {
  active: "green",
  payment_failed: "red",
  ending: "yellow",
};

/** What a page of the hosting service is called: its name on the web, without `www.`. */
const siteOf = (url: string) => new URL(url).hostname.replace(/^www\./, "");

/**
 * Administration → Subscription (ADR-0148): what the owner of a hosted instance pays for. Every change is
 * confirmed at the service that hosts it: the buttons only lead there.
 */
export function SubscriptionSettings() {
  const t = useTranslations("subscription");
  const tc = useTranslations();
  const view = useInstanceSubscription();

  if (view.isPending) return <PanelSkeleton />;
  if (view.isError)
    return (
      <Alert color="red" icon={<IconInfoCircle size={18} />}>
        {errorMessage(view.error, tc)}
      </Alert>
    );
  const { account_url, subscription } = view.data;
  const site = siteOf(account_url);

  if (!subscription)
    return (
      <Alert color="yellow" icon={<IconInfoCircle size={18} />} title={t("unread.title", { site })}>
        <div className="flex flex-col gap-3">
          <p className="m-0">{t("unread.text")}</p>
          <div className="flex flex-wrap gap-2">
            <Button
              size="xs"
              variant="default"
              leftSection={<IconRefresh size={14} aria-hidden="true" />}
              loading={view.isFetching}
              onClick={() => void view.refetch()}
            >
              {t("unread.again")}
            </Button>
            <Leave href={account_url}>{t("manage", { site })}</Leave>
          </div>
        </div>
      </Alert>
    );

  return (
    <div className="flex flex-col gap-4">
      <Plan view={view.data} subscription={subscription} site={site} />
      {subscription.credit && (
        <Credit credit={subscription.credit} href={subscription.links.credit ?? null} />
      )}
      {subscription.upgrades.length > 0 && <Larger subscription={subscription} site={site} />}
    </div>
  );
}

/** A button that opens a page of the hosting service. The screenshot tour never follows it. */
function Leave({
  href,
  icon,
  filled = false,
  label,
  children,
}: {
  href: string;
  icon?: ReactNode;
  filled?: boolean;
  label?: string;
  children: ReactNode;
}) {
  return (
    <Button
      component="a"
      href={href}
      size="xs"
      variant={filled ? "filled" : "default"}
      leftSection={icon}
      rightSection={<IconExternalLink size={14} aria-hidden="true" />}
      aria-label={label}
      data-tour="skip"
    >
      {children}
    </Button>
  );
}

function usePrice() {
  const t = useTranslations("subscription");
  const format = useFormatter();
  return ({ cents, currency, interval }: Price) =>
    t(`price.${interval}`, {
      price: format.number(cents / 100, {
        style: "currency",
        currency,
        // "29 €", and "29.50 €" when there are cents.
        minimumFractionDigits: cents % 100 === 0 ? 0 : 2,
      }),
    });
}

function Plan({
  view,
  subscription: s,
  site,
}: {
  view: InstanceSubscription;
  subscription: HostedSubscription;
  site: string;
}) {
  const t = useTranslations("subscription");
  const format = useFormatter();
  const price = usePrice();
  const day = (at: string) => format.dateTime(new Date(at), { dateStyle: "long" });
  const card = s.links.payments;

  return (
    <Card
      id="subscription-plan"
      title={t("title")}
      intro={t("intro")}
      actions={
        <InfoBadge size="sm" variant="light" color={colors[s.status]} info={t(`status.${s.status}.about`)}>
          {t(`status.${s.status}.name`)}
        </InfoBadge>
      }
    >
      <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <span className="text-2xl font-semibold" data-testid="plan">
          {s.plan}
        </span>
        <span className="text-sm text-muted">{price(s.price)}</span>
      </div>
      {s.changing_to && (
        <Alert
          color="blue"
          icon={<IconInfoCircle size={18} />}
          title={t("changing.title", { plan: s.changing_to })}
        >
          {t("changing.text")}
        </Alert>
      )}
      {s.status === "payment_failed" && (
        <Alert color="red" icon={<IconCreditCard size={18} />} title={t("unpaid.title")}>
          {t("unpaid.text")}
        </Alert>
      )}
      {s.ends_at ? (
        <Alert
          color="yellow"
          icon={<IconInfoCircle size={18} />}
          title={t("ends.title", { date: day(s.ends_at) })}
        >
          {t("ends.text", { site })}
        </Alert>
      ) : (
        s.renews_at && <p className="m-0 text-sm">{t("renews", { date: day(s.renews_at) })}</p>
      )}
      <Used view={view} limits={s.limits} />
      <div className="flex flex-wrap gap-2">
        {card && (
          <Leave
            href={card}
            filled={s.status === "payment_failed"}
            icon={<IconCreditCard size={14} aria-hidden="true" />}
          >
            {t("payments")}
          </Leave>
        )}
        <Leave href={view.account_url}>{t("manage", { site })}</Leave>
      </div>
    </Card>
  );
}

/** What the instance uses of its plan: the people, and the disk when the server is its own. */
function Used({ view, limits }: { view: InstanceSubscription; limits: Limits }) {
  const t = useTranslations("subscription.used");
  const { people, disk } = view;
  return (
    <div className="grid gap-4 sm:grid-cols-2">
      <Meter
        name={t("people")}
        value={
          limits.people
            ? t("peopleOf", { count: people, most: limits.people })
            : t("peopleAll", { count: people })
        }
        part={limits.people ? people / limits.people : null}
      />
      {disk ? (
        <Meter
          name={t("disk")}
          value={t("diskOf", { used: formatBytes(disk.used_bytes), total: formatBytes(disk.total_bytes) })}
          part={disk.used_bytes / disk.total_bytes}
        />
      ) : (
        limits.disk_gb && (
          <Meter name={t("disk")} value={formatBytes(limits.disk_gb * 1024 ** 3)} part={null} />
        )
      )}
    </div>
  );
}

function Meter({ name, value, part }: { name: string; value: string; part: number | null }) {
  return (
    <div className="flex flex-col gap-1">
      <div className="flex flex-wrap justify-between gap-x-3 text-sm">
        <span className="text-muted">{name}</span>
        <span>{value}</span>
      </div>
      {part !== null && (
        <Progress
          value={Math.min(100, part * 100)}
          color={part > 1 ? "red" : part >= 0.9 ? "yellow" : "accent"}
          size="sm"
          aria-label={`${name}: ${value}`}
        />
      )}
    </div>
  );
}

function Credit({
  credit,
  href,
}: {
  credit: NonNullable<HostedSubscription["credit"]>;
  href: string | null;
}) {
  const t = useTranslations("subscription.credit");
  const format = useFormatter();
  return (
    <Card
      id="subscription-credit"
      title={t("title")}
      intro={t("intro")}
      badge={
        credit.cents === 0 && (
          <InfoBadge size="sm" variant="light" color="red" info={t("emptyAbout")}>
            {t("empty")}
          </InfoBadge>
        )
      }
      actions={
        href && (
          <Leave href={href} icon={<IconWallet size={14} aria-hidden="true" />}>
            {t("add")}
          </Leave>
        )
      }
    >
      <span className="text-lg font-semibold" data-testid="credit">
        {format.number(credit.cents / 100, { style: "currency", currency: credit.currency })}
      </span>
    </Card>
  );
}

function Larger({ subscription: s, site }: { subscription: HostedSubscription; site: string }) {
  const t = useTranslations("subscription.larger");
  const price = usePrice();
  return (
    <Card id="subscription-larger" title={t("title")} intro={t("intro", { site })}>
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
        {s.upgrades.map((u, i) => (
          <li
            key={u.plan}
            className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-surface px-3 py-2"
          >
            <div className="flex min-w-0 flex-col gap-0.5">
              <span className="flex flex-wrap items-baseline gap-x-2">
                <span className="text-sm font-semibold">{u.plan}</span>
                <span className="text-xs text-muted">{price(u.price)}</span>
              </span>
              <span className="flex flex-wrap gap-x-3 text-xs text-muted">
                {u.limits.people && <span>{t("people", { count: u.limits.people })}</span>}
                {u.limits.disk_gb && (
                  <span>{t("disk", { size: formatBytes(u.limits.disk_gb * 1024 ** 3) })}</span>
                )}
              </span>
            </div>
            <Leave href={u.url} filled={i === 0} icon={<IconArrowUp size={14} aria-hidden="true" />}>
              {t("switch", { plan: u.plan })}
            </Leave>
          </li>
        ))}
      </ul>
    </Card>
  );
}
