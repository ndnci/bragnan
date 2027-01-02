"use client";

import { Button, UnstyledButton } from "@mantine/core";
import { IconChevronRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { HOME_SYSTEMS, isHomeSystem, type ConnectedHome, type HomeSystem } from "@bragnan/client/home";
import { useApiConnections, useApiServices } from "@/lib/api";
import { useAddHub, useCreateHome } from "@/lib/home";
import { useUi } from "@/lib/store";
import { ServiceMark } from "../BrandLogo";
import { Explained } from "../Explain";
import { FormModal } from "../FormModal";
import { AddApi, brandOf } from "../panels/ApisSettings";
import { ListSkeleton, useNotify } from "../panels/ui";

/** Adds a system to a home: one the person connected already, or a new one. `home: null`: their first home, made with it. */
export function ConnectWindow({ home, onClose }: { home: ConnectedHome | null; onClose: () => void }) {
  const t = useTranslations("homes.connect");
  const th = useTranslations("homes");
  const tips = useTranslations("tips.home");
  const notify = useNotify();
  const go = useUi((s) => s.go);
  const connections = useApiConnections();
  const services = useApiServices();
  const create = useCreateHome();
  const add = useAddHub();
  const [system, setSystem] = useState<HomeSystem | null>(null);
  const there = new Set(home?.hubs.map((h) => h.connection_id));
  const ready = (connections.data ?? []).filter((c) => isHomeSystem(c.setup?.service) && !there.has(c.id));
  const nameOf = (id: string) => services.data?.find((s) => s.id === id)?.name ?? id;
  const put = async (connection_id: string) => {
    try {
      const id = home?.id ?? (await create.mutateAsync(th("first"))).id;
      await add.mutateAsync({ id, connection_id });
      onClose();
      go({ panel: "home", home: id });
    } catch (e) {
      notify.error(e);
    }
  };
  if (system)
    return (
      <AddApi
        opened
        start={{ service: system, name: "", changes: true }}
        only={{
          title: t("system", { name: nameOf(system) }),
          about: t(`systems.${system}`),
          changes: t("changes"),
        }}
        onAdded={(c) => void put(c.id)}
        onClose={() => setSystem(null)}
      />
    );
  return (
    <FormModal opened onClose={onClose} title={home ? t("title", { name: home.name }) : t("first")} size="md">
      <div className="flex flex-col gap-5">
        {(connections.isPending || services.isPending) && <ListSkeleton rows={2} />}
        {ready.length > 0 && (
          <section className="flex flex-col gap-2">
            <h3 className="m-0 text-sm font-medium">{t("yours")}</h3>
            <ul className="m-0 flex list-none flex-col gap-2 p-0">
              {ready.map((c) => (
                <li
                  key={c.id}
                  className="flex items-center gap-3 rounded-xl border border-line bg-surface p-3"
                >
                  <ServiceMark brand={brandOf(c.setup?.service)} name={c.name} size={24} />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-sm font-medium" dir="auto">
                      {c.name}
                    </span>
                    <span className="block truncate text-xs text-muted" dir="ltr">
                      {c.setup?.base_url}
                    </span>
                  </span>
                  <Explained info={tips("put")}>
                    <Button
                      size="compact-sm"
                      variant="light"
                      aria-label={t("putName", { name: c.name })}
                      loading={add.isPending && add.variables?.connection_id === c.id}
                      onClick={() => void put(c.id)}
                    >
                      {t("put")}
                    </Button>
                  </Explained>
                </li>
              ))}
            </ul>
          </section>
        )}
        <section className="flex flex-col gap-2">
          {ready.length > 0 && <h3 className="m-0 text-sm font-medium">{t("new")}</h3>}
          <ul className="m-0 flex list-none flex-col gap-2 p-0">
            {HOME_SYSTEMS.map((id) => (
              <li key={id}>
                <UnstyledButton
                  className="flex w-full items-center gap-3 rounded-xl border border-line bg-surface p-3 transition-colors hover:border-accent"
                  onClick={() => setSystem(id)}
                >
                  <ServiceMark brand={brandOf(id)} name={nameOf(id)} size={28} />
                  <span className="min-w-0 flex-1">
                    <span className="block text-sm font-medium">{nameOf(id)}</span>
                    <span className="block text-xs text-muted">{t(`systems.${id}`)}</span>
                  </span>
                  <IconChevronRight size={16} className="shrink-0 text-muted" aria-hidden="true" />
                </UnstyledButton>
              </li>
            ))}
          </ul>
        </section>
        <p className="m-0 text-xs text-muted">{t("others")}</p>
      </div>
    </FormModal>
  );
}
