"use client";

import { UnstyledButton } from "@mantine/core";
import { type Icon, IconChevronRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { menuFor } from "@/lib/access";
import {
  useBank,
  useCalendarAccounts,
  useContactAccounts,
  useGithub,
  useHealthData,
  useMailAccounts,
  useMe,
  useMyAddresses,
  useOAuthConnections,
} from "@/lib/api";
import { useUi } from "@/lib/store";
import { Card } from "./ui";

/** How many of each kind the person connected; nothing while it is not known, or could not be read. */
const COUNTS: Record<string, () => number | undefined> = {
  email: function useEmail() {
    return useMailAccounts().data?.length;
  },
  addresses: function useAddresses() {
    return useMyAddresses().data?.addresses.length;
  },
  calendars: function useCalendars() {
    return useCalendarAccounts().data?.accounts.length;
  },
  contacts: function useContacts() {
    return useContactAccounts().data?.accounts.length;
  },
  github: function useGithubAccount() {
    const { data } = useGithub();
    return data && (data.account ? 1 : 0);
  },
  bank: function useBanks() {
    return useBank().data?.sources.length;
  },
  healthData: function usePhones() {
    return useHealthData().data?.phones.length;
  },
  connections: function useConnections() {
    return useOAuthConnections().data?.length;
  },
};

/** My Bragnan → My accounts: every kind of account that can be connected here, and how many are. */
export function AccountsOverview() {
  const t = useTranslations("accounts.overview");
  const { data: me } = useMe();
  const kinds = menuFor(me, "account").find((e) => e.id === "mine")?.tabs ?? [];
  return (
    <Card id="accounts-overview" title={t("title")} intro={t("intro")}>
      <ul className="m-0 grid list-none grid-cols-1 gap-2 p-0 sm:grid-cols-2" aria-label={t("title")}>
        {kinds
          .filter((k) => k.id in COUNTS)
          .map((k) => (
            <Kind key={k.id} id={k.id} icon={k.icon} />
          ))}
      </ul>
    </Card>
  );
}

function Kind({ id, icon: Mark }: { id: string; icon: Icon }) {
  const t = useTranslations("accounts.overview");
  const ts = useTranslations("settings.tabs");
  const count = COUNTS[id]!();
  const openSettings = useUi((s) => s.openSettings);
  return (
    <li>
      <UnstyledButton
        className="flex h-full w-full items-center gap-3 rounded-xl border border-line bg-surface p-3 hover:border-accent"
        data-kind={id}
        onClick={() => openSettings(id)}
      >
        <Mark size={20} stroke={1.6} className="shrink-0 text-accent" aria-hidden="true" />
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-sm font-medium">{ts(id)}</span>
          <span className="text-xs text-muted">
            {t(`about.${id}`)}
            {count ? ` · ${t("count", { count })}` : ""}
          </span>
        </span>
        <IconChevronRight size={16} className="shrink-0 text-muted" aria-hidden="true" />
      </UnstyledButton>
    </li>
  );
}
