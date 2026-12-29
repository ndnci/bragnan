"use client";

import { Button } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconAdjustments, IconMessage2, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useRemoveLocalModel,
  useUpdateProvider,
  type InstalledLocalModel,
  type LocalModelsStatus,
  type LocalModelsView,
} from "@/lib/api";
import { usedPlaces } from "@/lib/localModels";
import { InfoBadge, Explained } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, useNotify } from "../ui";
import { Download } from "./Download";
import { ModelSettingsForm } from "./ModelSettings";
import { RatingFace, Uses, useSizes } from "./Rating";

const ANSWERS = ["chat", "code", "vision"];

/** The models on this server, and those on their way. */
export function Installed({ view, status }: { view: LocalModelsView; status: LocalModelsStatus }) {
  const t = useTranslations("settings.localModels");
  const { bytes } = useSizes();
  const used = status.installed.reduce((sum, m) => sum + m.size, 0);
  const nothing = status.installed.length + status.installing.length === 0;
  return (
    <Card
      id="local-models-installed"
      title={t("mine.title")}
      intro={used > 0 ? t("mine.intro", { size: bytes(used) }) : t("mine.introEmpty")}
    >
      {nothing && <Empty>{t("mine.empty")}</Empty>}
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("mine.title")}>
        {status.installing.map((i) => (
          <li
            key={i.name}
            data-testid={`local-install-${i.name}`}
            className="flex flex-col gap-2 rounded-xl border border-line px-3 py-2.5"
          >
            <b className="text-sm break-all">{i.name}</b>
            <Download install={i} />
          </li>
        ))}
        {status.installed.map((m) => (
          <InstalledRow
            key={m.name}
            model={m}
            providerId={view.provider_id ?? null}
            isDefault={view.default_model === m.name}
          />
        ))}
      </ul>
    </Card>
  );
}

function InstalledRow({
  model: m,
  providerId,
  isDefault,
}: {
  model: InstalledLocalModel;
  providerId: string | null;
  isDefault: boolean;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("settings.localModels");
  const format = useFormatter();
  const { bytes } = useSizes();
  const notify = useNotify();
  const update = useUpdateProvider();
  const [open, setOpen] = useState<"settings" | "remove" | null>(null);
  const close = () => setOpen(null);
  const answers = m.uses.some((u) => ANSWERS.includes(u));
  return (
    <li
      data-testid={`local-installed-${m.name}`}
      className="flex flex-col gap-2.5 rounded-xl border border-line px-3 py-2.5"
    >
      <div className="flex items-start gap-3">
        <RatingFace assessment={m.assessment} />
        <div className="flex min-w-0 flex-1 flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-2">
            <b className="text-sm break-all">{m.name}</b>
            {isDefault && (
              <InfoBadge size="sm" variant="light" color="accent" info={t("mine.defaultInfo")}>
                {t("mine.default")}
              </InfoBadge>
            )}
          </div>
          <p className="m-0 text-xs text-muted">
            {[bytes(m.size), answers && m.context && t("facts.context", { tokens: format.number(m.context) })]
              .filter(Boolean)
              .join(" · ")}
          </p>
          <Uses uses={m.uses} />
        </div>
      </div>
      <div className="flex flex-wrap justify-end gap-2">
        {answers && !isDefault && providerId && (
          <Explained info={tips("model.makeDefault")}>
            <Button
              size="compact-sm"
              variant="subtle"
              leftSection={<IconMessage2 size={14} aria-hidden="true" />}
              loading={update.isPending}
              onClick={() =>
                update.mutate(
                  { id: providerId, body: { default_model: m.name } },
                  { onSuccess: () => notify.saved(), onError: notify.error },
                )
              }
            >
              {t("mine.makeDefault")}
            </Button>
          </Explained>
        )}
        <Button
          size="compact-sm"
          variant="default"
          leftSection={<IconAdjustments size={14} aria-hidden="true" />}
          onClick={() => setOpen("settings")}
        >
          {t("advanced.open")}
        </Button>
        <Button
          size="compact-sm"
          variant="subtle"
          color="red"
          leftSection={<IconTrash size={14} aria-hidden="true" />}
          onClick={() => setOpen("remove")}
        >
          {t("remove.open")}
        </Button>
      </div>
      <FormModal
        opened={open === "settings"}
        onClose={close}
        title={t("advanced.title", { name: m.name })}
        size="md"
      >
        <ModelSettingsForm name={m.name} onDone={close} />
      </FormModal>
      <FormModal
        opened={open === "remove"}
        onClose={close}
        title={t("remove.title", { name: m.name })}
        size="md"
      >
        <Remove model={m} onDone={close} />
      </FormModal>
    </li>
  );
}

/** Removes a model; one that is used somewhere is only removed once that was read. */
function Remove({ model, onDone }: { model: InstalledLocalModel; onDone: () => void }) {
  const t = useTranslations("settings.localModels.remove");
  const { bytes } = useSizes();
  const notify = useNotify();
  const remove = useRemoveLocalModel();
  const used = remove.data && !remove.data.removed ? remove.data.used : null;
  const kept = used?.memory_search ?? false;
  return (
    <div className="flex flex-col gap-4 text-sm">
      {!used && <p className="m-0">{t("what", { size: bytes(model.size) })}</p>}
      {used && (
        <Alert color={kept ? "red" : "yellow"} title={t(kept ? "keptTitle" : "usedTitle")} role="alert">
          {kept ? (
            t("kept")
          ) : (
            <div className="flex flex-col gap-2">
              <ul className="m-0 list-disc ps-4">
                {usedPlaces(used).map(({ place, count }) => (
                  <li key={place}>{t(`places.${place}`, { count })}</li>
                ))}
              </ul>
              <p className="m-0">{t("usedThen")}</p>
            </div>
          )}
        </Alert>
      )}
      <FormActions onCancel={onDone}>
        {!kept && (
          <Button
            color="red"
            loading={remove.isPending}
            onClick={() =>
              remove.mutate(
                { name: model.name, force: Boolean(used) },
                { onSuccess: (r) => r.removed && onDone(), onError: notify.error },
              )
            }
          >
            {t(used ? "anyway" : "confirm")}
          </Button>
        )}
      </FormActions>
    </div>
  );
}
