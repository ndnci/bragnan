"use client";

import { Alert, Button } from "@mantine/core";
import { IconAlertTriangle, IconApi, IconArrowDown, IconArrowUp, IconPlus } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useApiConnections,
  useChooseAppConnection,
  useUpdateApiConnection,
  type ApiConnection,
  type AppPageConnection,
} from "@/lib/api";
import { brandLogos, type Brand } from "@/lib/brandLogos";
import { useUi } from "@/lib/store";
import { ServiceMark } from "../../BrandLogo";
import { confirmAction } from "../../Confirm";
import { FormModal } from "../../FormModal";
import { Select } from "../../Select";
import { AddApi } from "../ApisSettings";
import { ListSkeleton, useNotify } from "../ui";
import { localized } from "./text";

/**
 * "Configure" (ADR-0139): for each API the page of an app needs, which connection of the person it goes
 * through. Those to the same API come first; a new one is prepared with what the app says of its API,
 * and only the key is left to give.
 */
export function AppConnections({
  appId,
  name,
  connections,
  onClose,
}: {
  appId: string;
  name: string;
  connections: AppPageConnection[];
  onClose: () => void;
}) {
  const t = useTranslations("apps.connect");
  const tc = useTranslations("common");
  const mine = useApiConnections();
  return (
    <FormModal opened onClose={onClose} title={t("title", { name })} size="lg">
      <div className="flex flex-col gap-4">
        <p className="m-0 text-sm text-muted">{t("intro")}</p>
        {!mine.data ? (
          <ListSkeleton rows={connections.length} />
        ) : (
          <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("listLabel")}>
            {connections.map((c) => (
              <Needed key={c.name} appId={appId} needed={c} mine={mine.data.filter((m) => m.setup)} />
            ))}
          </ul>
        )}
        <div className="flex justify-end">
          <Button variant="default" onClick={onClose}>
            {tc("close")}
          </Button>
        </div>
      </div>
    </FormModal>
  );
}

function Needed({
  appId,
  needed: n,
  mine,
}: {
  appId: string;
  needed: AppPageConnection;
  mine: ApiConnection[];
}) {
  const t = useTranslations("apps.connect");
  const locale = useLocale();
  const notify = useNotify();
  const choose = useChooseAppConnection(appId);
  const update = useUpdateApiConnection();
  const qc = useQueryClient();
  const openSettings = useUi((s) => s.openSettings);
  const [adding, setAdding] = useState(false);
  const title = localized(n.title, locale);
  const brand = n.service && n.service in brandLogos ? (n.service as Brand) : null;

  const set = async (id: string | null) => {
    // Its key would go to another address than the one this app was made for: the person says so.
    if (id && !n.fitting.includes(id)) {
      const other = mine.find((m) => m.id === id);
      const yes = await confirmAction({
        title: t("otherTitle"),
        message: t("otherBody", { api: title, connection: other?.name ?? "" }),
        confirmLabel: t("otherConfirm"),
      });
      if (!yes) return;
    }
    choose.mutate({ name: n.name, connection_id: id }, { onError: notify.error });
  };
  const option = (m: ApiConnection) => ({
    value: m.id,
    label: m.name,
    hint: m.setup?.base_url,
    icon: <IconApi size={18} aria-hidden="true" />,
  });
  const fitting = mine.filter((m) => n.fitting.includes(m.id));
  const others = mine.filter((m) => !n.fitting.includes(m.id));
  const problem = n.chosen?.problem;

  return (
    <li className="flex flex-col gap-3 rounded-2xl border border-line bg-bg p-4">
      <div className="flex min-w-0 items-center gap-3">
        <ServiceMark brand={brand} name={title} />
        <div className="min-w-0 flex-1">
          <h3 className="m-0 text-[15px] font-semibold [overflow-wrap:anywhere]">{title}</h3>
          {n.setup && (
            <p className="m-0 text-xs text-muted [overflow-wrap:anywhere]" dir="ltr">
              {n.setup.base_url}
            </p>
          )}
        </div>
      </div>
      <Asked label={t("reads")} list={n.reads} icon={IconArrowDown} />
      <Asked label={t("sends")} list={n.sends} icon={IconArrowUp} />
      <div className="flex flex-wrap items-end gap-2">
        <Select
          className="min-w-0 flex-[1_1_220px]"
          label={t("connection")}
          description={t(fitting.length > 0 ? "connectionHint" : "noneFits", { api: title })}
          placeholder={t("choose")}
          clearable
          value={n.chosen?.id ?? null}
          onChange={(v) => void set(v)}
          data={[
            ...(fitting.length > 0 ? [{ group: t("sameApi"), items: fitting.map(option) }] : []),
            ...(others.length > 0 ? [{ group: t("otherApis"), items: others.map(option) }] : []),
          ]}
        />
        <Button
          variant={fitting.length === 0 && !n.chosen ? "filled" : "default"}
          leftSection={<IconPlus size={16} aria-hidden="true" />}
          onClick={() => setAdding(true)}
        >
          {t("add")}
        </Button>
      </div>
      {problem && n.chosen && (
        <Alert
          color="yellow"
          variant="light"
          role="status"
          p="xs"
          icon={<IconAlertTriangle size={16} aria-hidden="true" />}
        >
          <div className="flex flex-wrap items-center gap-2">
            <span className="min-w-0 flex-[1_1_200px]">
              {t(`problems.${problem}`, { connection: n.chosen.name })}
            </span>
            {problem === "waiting" ? (
              <Button size="compact-sm" variant="default" onClick={() => openSettings("apis")}>
                {t("openApis")}
              </Button>
            ) : (
              <Button
                size="compact-sm"
                variant="default"
                loading={update.isPending}
                onClick={() =>
                  update.mutate(
                    {
                      id: n.chosen!.id,
                      body: problem === "off" ? { enabled: true } : { allow_changes: true },
                    },
                    {
                      onSuccess: () => void qc.invalidateQueries({ queryKey: ["apps", appId, "page"] }),
                      onError: notify.error,
                    },
                  )
                }
              >
                {t(problem === "off" ? "turnOn" : "allowChanges")}
              </Button>
            )}
          </div>
        </Alert>
      )}
      {adding && (
        <AddApi
          opened
          start={{
            service: n.service ?? undefined,
            setup: n.setup ?? undefined,
            name: title,
            changes: n.sends.length > 0,
          }}
          onAdded={(c) => choose.mutate({ name: n.name, connection_id: c.id }, { onError: notify.error })}
          onClose={() => setAdding(false)}
        />
      )}
    </li>
  );
}

/** What the page asks of an API, as the permissions of the app say it. */
function Asked({ label, list, icon: Icon }: { label: string; list: string[]; icon: typeof IconArrowUp }) {
  if (list.length === 0) return null;
  return (
    <div className="flex flex-col gap-1">
      <span className="flex items-center gap-1 text-xs text-muted">
        <Icon size={14} aria-hidden="true" />
        {label}
      </span>
      <ul className="m-0 flex list-none flex-wrap gap-1 p-0" aria-label={label}>
        {list.map((a) => (
          <li key={a} className="max-w-full">
            <code className="text-xs [overflow-wrap:anywhere]" dir="ltr">
              {a}
            </code>
          </li>
        ))}
      </ul>
    </div>
  );
}
