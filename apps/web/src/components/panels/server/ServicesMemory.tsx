"use client";

import { Button, NumberInput, Progress } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconAdjustments } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { DisabledReason } from "@/components/Explain";
import {
  useServer,
  useServerUse,
  type ServerAction,
  type ServerInfo,
  type ServerServiceMemory,
} from "@/lib/api";
import { Command } from "../../Copy";
import { useSizes } from "../localModels/Rating";
import { Card } from "../ui";
import { PartMark } from "./PartMark";
import { ServerJobModal } from "./ServerJob";

type MemoryAction = Extract<ServerAction, { kind: "memory" }>;

/** The name of a service: the optional parts have theirs already. */
function useServiceName() {
  const t = useTranslations("server");
  return (s: ServerServiceMemory["service"]) =>
    s === "api" || s === "worker" || s === "web" ? t(`memory.${s}.name`) : t(`parts.${s}.name`);
}

/** What each service of Bragnan uses now, in bytes; none without the manager. */
function useUsed() {
  const parts = useServerUse().data?.parts ?? [];
  return (service: string) => parts.find((p) => p.of === "bragnan" && p.name === service)?.memory_bytes;
}

/** How much memory each service may take (ADR-0133): the manager changes it, and starts that service again. */
export function ServicesMemory({
  server,
  busy,
  onPlatform,
}: {
  server: ServerInfo;
  busy: string | null;
  onPlatform: boolean;
}) {
  const t = useTranslations("server.memory");
  const name = useServiceName();
  const used = useUsed();
  const { bytes } = useSizes();
  const [action, setAction] = useState<MemoryAction | null>(null);
  const services = (server.status?.memory ?? []).filter((m) => m.installed);

  if (services.length === 0)
    return (
      <Card
        id="server-memory"
        title={t("title")}
        intro={t(onPlatform ? "onPlatform" : server.manager ? "silent" : "needsManager")}
      >
        {!onPlatform && (
          <Command>{server.manager ? "./install.sh status" : "./install.sh memory worker 3072"}</Command>
        )}
      </Card>
    );
  return (
    <Card id="server-memory" title={t("title")} intro={t("intro")}>
      <ul className="m-0 flex list-none flex-col gap-3 p-0">
        {services.map((m) => {
          const now = used(m.service);
          const most = m.mb == null ? null : m.mb * 2 ** 20;
          const share = now != null && most ? (now / most) * 100 : null;
          return (
            <li
              key={m.service}
              data-testid={`memory-${m.service}`}
              className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-surface p-3"
            >
              <div className="flex min-w-0 basis-full items-start gap-3 sm:flex-[1_1_280px]">
                <PartMark of={m.service} />
                <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                  <b className="text-sm">{name(m.service)}</b>
                  <span className="text-xs text-muted">
                    {most === null
                      ? now == null
                        ? t("unlimited")
                        : t("usesUnlimited", { used: bytes(now) })
                      : now == null
                        ? t("limit", { most: bytes(most) })
                        : t("uses", { used: bytes(now), most: bytes(most) })}
                    {m.chosen && ` ${t("chosen")}`}
                  </span>
                  {share !== null && (
                    <Progress
                      size="sm"
                      value={share}
                      color={share >= 90 ? "red" : share >= 75 ? "yellow" : "accent"}
                      aria-label={name(m.service)}
                    />
                  )}
                </div>
              </div>
              <DisabledReason reason={busy}>
                <Button
                  size="xs"
                  variant="default"
                  leftSection={<IconAdjustments size={14} aria-hidden="true" />}
                  disabled={Boolean(busy)}
                  aria-label={t("changeOf", { name: name(m.service) })}
                  onClick={() =>
                    setAction({ kind: "memory", service: m.service, mb: m.chosen ? m.mb : null })
                  }
                >
                  {t("change")}
                </Button>
              </DisabledReason>
            </li>
          );
        })}
      </ul>
      <Change action={action} onChange={setAction} onClose={() => setAction(null)} />
    </Card>
  );
}

function Change({
  action,
  onChange,
  onClose,
}: {
  action: MemoryAction | null;
  onChange: (action: MemoryAction) => void;
  onClose: () => void;
}) {
  const t = useTranslations("server.memory");
  const common = useTranslations("common");
  const status = useServer().data?.status;
  const used = useUsed();
  const { bytes, mbSuffix } = useSizes();
  const m = status?.memory?.find((s) => s.service === action?.service);
  const machine = Math.floor((status?.memory_bytes ?? 0) / 2 ** 20);
  const mb = action?.mb ?? null;
  const now = m && used(m.service);
  const reason = !m
    ? null
    : mb === (m.chosen ? m.mb : null)
      ? common("nothingChanged")
      : mb !== null && (mb < m.least_mb || mb > machine)
        ? t("range", { min: bytes(m.least_mb * 2 ** 20), max: bytes(machine * 2 ** 20) })
        : null;
  return (
    <ServerJobModal action={action} onClose={onClose} blocked={reason}>
      {action && m && (
        <div className="flex flex-col gap-3 text-sm">
          <p className="m-0">{t(`${kindOf(action.service)}.about`)}</p>
          <NumberInput
            label={t("most")}
            description={t("range", { min: bytes(m.least_mb * 2 ** 20), max: bytes(machine * 2 ** 20) })}
            placeholder={t("auto", { value: bytes(m.default_mb * 2 ** 20) })}
            allowDecimal={false}
            allowNegative={false}
            step={256}
            suffix={mbSuffix}
            thousandSeparator=" "
            value={mb ?? ""}
            onChange={(v) => onChange({ ...action, mb: v === "" ? null : Number(v) })}
          />
          <p className="m-0 text-xs text-muted">{t("empty")}</p>
          {now != null && (mb ?? m.default_mb) * 2 ** 20 < now && (
            <Alert color="yellow" role="status">
              {t("belowUse", { used: bytes(now) })}
            </Alert>
          )}
          <p className="m-0 text-muted">{t("restarts")}</p>
        </div>
      )}
    </ServerJobModal>
  );
}

/** The services of every install say what more memory brings them; an optional part, that it is its own. */
const kindOf = (s: ServerServiceMemory["service"]) =>
  s === "api" || s === "worker" || s === "web" ? s : "part";
