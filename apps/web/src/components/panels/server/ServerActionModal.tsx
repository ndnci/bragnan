"use client";

import { Checkbox } from "@mantine/core";
import { useFormatter, useTranslations } from "next-intl";
import { Notice } from "@/components/Notice";
import { useServer, useUpdates, type ServerAction, type ServerComponent } from "@/lib/api";
import { isBefore } from "@/lib/updates";
import { ServerJobModal } from "./ServerJob";

/**
 * Memory of each optional part, in GiB: what it takes when nobody uses it, measured, and its most (its limit in
 * compose.yml). What the local models need varies.
 */
const MEMORY: Record<Exclude<ServerComponent, "models">, { rest?: number; most: number }> = {
  antivirus: { rest: 1, most: 3 },
  voice: { rest: 0.075, most: 2 },
  sandbox: { rest: 0.01, most: 1 },
  relaynest: { most: 1 },
  search: { rest: 0.17, most: 0.5 },
  signal: { rest: 0.13, most: 0.75 },
  tunnels: { most: 0.5 },
};
/** Those whose most depends on something. */
const VARIES = ["voice", "antivirus", "sandbox"] as const;

/** What a part takes, at rest and at most, in words. */
export function usePartMemory() {
  const t = useTranslations("server.parts");
  const format = useFormatter();
  const size = (gib: number) =>
    gib < 0.5
      ? format.number(gib * 1024, { style: "unit", unit: "megabyte", maximumSignificantDigits: 2 })
      : format.number(gib, { style: "unit", unit: "gigabyte", maximumFractionDigits: 2 });
  return (part: Exclude<ServerComponent, "models">) => {
    const { rest, most } = MEMORY[part];
    const varies = VARIES.find((v) => v === part);
    const need = size(most);
    return {
      most,
      /** Beside the part. */
      short: rest === undefined ? t("needs", { need }) : t("needsRest", { rest: size(rest), need }),
      /** Before it is installed, with what is free. */
      whole: (free: number) => [
        rest === undefined
          ? t("memory", { need, free: size(free) })
          : t("memoryRest", { rest: size(rest), need, free: size(free) }),
        varies ? t(`most.${varies}`) : null,
      ],
    };
  };
}

/** Asks for one action of the manager, with what it does said first, then follows it. */
export function ServerActionModal({
  action,
  onChange,
  onClose,
}: {
  action: ServerAction | null;
  /** The action itself has a choice: whether the models go with the part that runs them. */
  onChange: (action: ServerAction) => void;
  onClose: () => void;
}) {
  return (
    <ServerJobModal action={action} onClose={onClose}>
      {action && <Before action={action} onChange={onChange} />}
    </ServerJobModal>
  );
}

/** What the window says before an action starts. */
function Before({ action, onChange }: { action: ServerAction; onChange: (a: ServerAction) => void }) {
  const t = useTranslations("server");
  const format = useFormatter();
  const status = useServer().data?.status;
  const current = useUpdates().data?.current_version;
  const memoryOf = usePartMemory();
  const gib = (n: number) => format.number(n, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 });
  if (action.kind === "install") {
    const free = (status?.memory_available_bytes ?? 0) / 2 ** 30;
    const memory = action.component === "models" ? null : memoryOf(action.component);
    return (
      <div className="flex flex-col gap-2 text-sm">
        <p className="m-0">{t(`parts.${action.component}.what`)}</p>
        {memory === null ? (
          <p className="m-0">
            {t("parts.models.before", { disk: gib((status?.disk_free_bytes ?? 0) / 2 ** 30) })}
          </p>
        ) : (
          memory
            .whole(free)
            .filter(Boolean)
            .map((line) => (
              <p key={line} className="m-0">
                {line}
              </p>
            ))
        )}
        {memory !== null && free < memory.most && <Notice tone="warn">{t("parts.short")}</Notice>}
      </div>
    );
  }
  if (action.kind === "uninstall")
    return (
      <div className="flex flex-col gap-3 text-sm">
        <p className="m-0">{t(`parts.${action.component}.removing`)}</p>
        {action.component === "models" && (
          <Checkbox
            label={t("parts.models.delete")}
            description={t("parts.models.deleteHelp")}
            checked={action.delete_models ?? false}
            onChange={(e) => onChange({ ...action, delete_models: e.currentTarget.checked })}
          />
        )}
      </div>
    );
  if (action.kind === "restart" || action.kind === "reboot")
    return (
      <div className="flex flex-col gap-2 text-sm">
        <p className="m-0">{t(`restart.${action.kind}.what`)}</p>
        <p className="m-0 text-muted">{t("restart.nothingLost")}</p>
      </div>
    );
  if (action.kind === "restore") {
    const madeBy = status?.backups?.find((b) => b.file === action.file)?.version;
    return (
      <div className="flex flex-col gap-3 text-sm">
        <ul className="m-0 flex list-disc flex-col gap-1 ps-5">
          {(["everyone", "lost", "first", "stops", "fails"] as const).map((line) => (
            <li key={line}>{t(`backups.restoring.${line}`)}</li>
          ))}
        </ul>
        {madeBy && current && isBefore(madeBy, current) && (
          <Checkbox
            label={t("backups.restoring.withVersion", { version: madeBy })}
            description={t("backups.restoring.withVersionHelp", { version: madeBy, current })}
            checked={action.with_version ?? false}
            onChange={(e) => onChange({ ...action, with_version: e.currentTarget.checked })}
          />
        )}
      </div>
    );
  }
  return <p className="m-0 text-sm">{t("backups.what")}</p>;
}
