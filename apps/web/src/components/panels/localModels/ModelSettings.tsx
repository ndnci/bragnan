"use client";

import { Button, NumberInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import type { Schemas } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  useLocalModelSettings,
  useSetLocalModelSettings,
  useSetLocalModelsSettings,
  type LocalModelsStatus,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { SubmitButton, Explained } from "../../Explain";
import { FormActions } from "../../FormModal";
import { Card, ListSkeleton, useNotify } from "../ui";

type Model = Schemas["LocalModelSettings"];
type Service = Schemas["LocalModelsServiceSettings"];

/** The bounds the server checks (crates/local-models/src/settings.rs). */
const MODEL_BOUNDS = {
  context: [512, 1_048_576],
  gpu_layers: [0, 999],
  threads: [1, 256],
  parallel: [1, 16],
} as const;
const MODEL_FIELDS = ["context", "gpu_layers", "threads", "parallel"] as const;

const SERVICE_BOUNDS = { loaded: [1, 20], idle_minutes: [1, 1440], memory_percent: [50, 99] } as const;
const SERVICE_FIELDS = ["loaded", "idle_minutes", "memory_percent"] as const;
/** What the service starts with (deploy/compose/compose.yml). */
const RECOMMENDED: Service = { loaded: 1, idle_minutes: 15, memory_percent: 90 };

const number = (v: string | number) => (typeof v === "number" ? v : null);

/** The settings of one model: empty means what the engine works out for this server. */
export function ModelSettingsForm({ name, onDone }: { name: string; onDone: () => void }) {
  const tAll = useTranslations();
  const settings = useLocalModelSettings(name);
  if (settings.isError) return <Alert color="red">{errorMessage(settings.error, tAll)}</Alert>;
  if (!settings.data) return <ListSkeleton rows={4} />;
  return <ModelFields name={name} now={settings.data} onDone={onDone} />;
}

function ModelFields({ name, now, onDone }: { name: string; now: Model; onDone: () => void }) {
  const tips = useTranslations("tips");
  const t = useTranslations("settings.localModels.advanced");
  const tAll = useTranslations();
  const save = useSetLocalModelSettings(name);
  const notify = useNotify();
  const [draft, setDraft] = useState<Model>(now);
  const errs = fieldErrors(save.error, tAll);
  const automatic = MODEL_FIELDS.every((f) => draft[f] == null);
  const changed = MODEL_FIELDS.some((f) => (draft[f] ?? null) !== (now[f] ?? null));
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate(draft, {
          onSuccess: () => {
            notify.saved();
            onDone();
          },
        });
      }}
    >
      <p className="m-0 text-sm">{t("intro")}</p>
      {MODEL_FIELDS.map((f) => (
        <NumberInput
          key={f}
          label={t(`fields.${f}.name`)}
          description={t(`fields.${f}.help`)}
          placeholder={t("automatic")}
          min={MODEL_BOUNDS[f][0]}
          max={MODEL_BOUNDS[f][1]}
          allowDecimal={false}
          value={draft[f] ?? ""}
          onChange={(v) => setDraft((d) => ({ ...d, [f]: number(v) }))}
          error={errs[f]}
        />
      ))}
      {save.isError && Object.keys(errs).length === 0 && (
        <Alert color="red">{errorMessage(save.error, tAll)}</Alert>
      )}
      <FormActions onCancel={onDone}>
        {!automatic && (
          <Explained info={tips("automatic")}>
            <Button
              variant="subtle"
              onClick={() => setDraft({ context: null, gpu_layers: null, threads: null, parallel: null })}
            >
              {t("recommended")}
            </Button>
          </Explained>
        )}
        <SubmitButton loading={save.isPending} disabled={!changed} reason={tAll("common.nothingChanged")}>
          {tAll("common.save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** How the server shares its memory between the models. */
export function ServiceSettingsCard({ status }: { status: LocalModelsStatus }) {
  const t = useTranslations("settings.localModels.service");
  const tAdvanced = useTranslations("settings.localModels.advanced");
  const tAll = useTranslations();
  const save = useSetLocalModelsSettings();
  const notify = useNotify();
  const now = status.settings;
  const [draft, setDraft] = useState<Partial<Record<keyof Service, number | null>>>({});
  const value = { ...now, ...draft };
  const errs = fieldErrors(save.error, tAll);
  const complete = SERVICE_FIELDS.every((f) => value[f] != null);
  const changed = SERVICE_FIELDS.some((f) => value[f] !== now[f]);
  const recommended = SERVICE_FIELDS.every((f) => value[f] === RECOMMENDED[f]);
  return (
    <Card id="local-models-service" title={t("title")} intro={t("intro")}>
      <form
        className="flex flex-col gap-4"
        onSubmit={(e) => {
          e.preventDefault();
          if (complete)
            save.mutate(value as Service, {
              onSuccess: () => {
                setDraft({});
                notify.saved();
              },
              onError: notify.error,
            });
        }}
      >
        {SERVICE_FIELDS.map((f) => (
          <NumberInput
            key={f}
            label={t(`fields.${f}.name`)}
            description={t(`fields.${f}.help`, { recommended: RECOMMENDED[f] })}
            min={SERVICE_BOUNDS[f][0]}
            max={SERVICE_BOUNDS[f][1]}
            allowDecimal={false}
            suffix={f === "memory_percent" ? " %" : undefined}
            value={value[f] ?? ""}
            onChange={(v) => setDraft((d) => ({ ...d, [f]: number(v) }))}
            error={errs[f]}
            required
          />
        ))}
        <div className="flex flex-wrap items-center justify-end gap-2">
          {!recommended && (
            <Button variant="subtle" onClick={() => setDraft(RECOMMENDED)}>
              {tAdvanced("recommended")}
            </Button>
          )}
          <SubmitButton
            loading={save.isPending}
            disabled={!complete || !changed}
            reason={complete ? tAll("common.nothingChanged") : undefined}
          >
            {tAll("common.save")}
          </SubmitButton>
        </div>
      </form>
    </Card>
  );
}
