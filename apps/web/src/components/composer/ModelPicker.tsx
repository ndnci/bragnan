"use client";

import { Button, Loader } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useClearModelChoice, useKeepModelChoice, useModelChoice, useProviderName } from "@/lib/api";
import { currentKey, groupModels, modelKey, type ChoosableModel } from "@bragnan/client/modelChoice";
import { useModelEnds } from "@/lib/modelEnds";
import { useUi } from "@/lib/store";
import { ProviderMark } from "../ProviderMark";
import { DisabledReason } from "../Explain";
import { FormModal } from "../FormModal";
import { Select } from "../Select";
import { useNotify } from "../panels/ui";

/** The space whose setting applies: a shared one when it is open, else the personal space. */
export function choicePlace(workspace: { id: string; kind: string } | undefined): string | null {
  return workspace && workspace.kind !== "personal" ? workspace.id : null;
}

/**
 * Chooses the model for the next message only, or for every message until changed (ADR-0076).
 * One list, by provider, of what the server says this person may choose here, with the current one
 * marked; "Use my settings" goes back to the profile.
 */
export function ModelPicker({ place }: { place: string | null }) {
  const t = useTranslations("modelChoice");
  const opened = useUi((s) => s.modelPicker);
  const setOpened = useUi((s) => s.setModelPicker);
  return (
    <FormModal opened={opened} onClose={() => setOpened(false)} title={t("title")} size="md">
      <PickerBody place={place} onDone={() => setOpened(false)} />
    </FormModal>
  );
}

function PickerBody({ place, onDone }: { place: string | null; onDone: () => void }) {
  const t = useTranslations("modelChoice");
  const notify = useNotify();
  const name = useProviderName();
  const ends = useModelEnds();
  const choice = useModelChoice(place);
  const keep = useKeepModelChoice();
  const clear = useClearModelChoice();
  const next = useUi((s) => s.nextModel);
  const setNext = useUi((s) => s.setNextModel);
  const current = currentKey(next, choice.data?.kept);
  const [picked, setPicked] = useState<string | null>(current);

  if (choice.isLoading || !choice.data) return <Loader size="sm" aria-label={t("loading")} />;
  const data = choice.data;
  const label = (m: ChoosableModel) => name({ label: m.provider_label, kind: m.provider_kind });
  const groups = groupModels(data.models, label);
  const selected = data.models.find((m) => modelKey(m) === picked) ?? null;
  const reason = !selected ? t("pickFirst") : null;
  const active = next !== null || data.kept !== null;

  const forNext = () => {
    if (!selected) return;
    setNext({ provider_id: selected.provider_id, provider_label: label(selected), model: selected.model });
    onDone();
  };
  const forAll = () => {
    if (!selected) return;
    keep.mutate(
      { provider_id: selected.provider_id, model: selected.model, workspace_id: place },
      {
        onSuccess: () => {
          setNext(null);
          notify.saved(t("keptSaved", { model: selected.model }));
          onDone();
        },
        onError: notify.error,
      },
    );
  };
  const reset = () => {
    setNext(null);
    if (!data.kept) {
      onDone();
      return;
    }
    clear.mutate(undefined, {
      onSuccess: () => {
        notify.saved(t("resetDone"));
        onDone();
      },
      onError: notify.error,
    });
  };

  if (!data.allowed)
    return (
      <div className="flex flex-col gap-3">
        <p className="m-0 text-sm text-muted">{t(data.off_by === "workspace" ? "offHere" : "offInstance")}</p>
        {active && (
          <Button variant="default" className="self-start" loading={clear.isPending} onClick={reset}>
            {t("useSettings")}
          </Button>
        )}
      </div>
    );

  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-sm text-muted">{t(data.failover ? "introFailover" : "intro")}</p>
      {data.models.length === 0 ? (
        <p className="m-0 text-sm text-muted">{t("none")}</p>
      ) : (
        <Select
          label={t("models")}
          placeholder={t("pickFirst")}
          data-autofocus
          allowDeselect={false}
          value={selected ? picked : null}
          onChange={setPicked}
          data={groups.map((g) => ({
            group: g.label,
            items: g.models.map((m) => ({
              value: modelKey(m),
              label: m.model,
              icon: <ProviderMark kind={g.kind} size={16} />,
              hint:
                [
                  modelKey(m) === current && t("currentInfo"),
                  m.sees != null && t(m.sees ? "readsPictures" : "textOnly"),
                  ends(m.ends)?.text,
                ]
                  .filter(Boolean)
                  .join(" ") || undefined,
            })),
          }))}
        />
      )}
      <div className="flex flex-wrap items-center justify-between gap-2">
        {active ? (
          <Button variant="subtle" color="gray" loading={clear.isPending} onClick={reset}>
            {t("useSettings")}
          </Button>
        ) : (
          <span />
        )}
        <div className="flex flex-wrap justify-end gap-2">
          <DisabledReason reason={reason}>
            <Button variant="default" disabled={!selected} onClick={forNext}>
              {t("forNext")}
            </Button>
          </DisabledReason>
          <DisabledReason reason={reason}>
            <Button disabled={!selected} loading={keep.isPending} onClick={forAll}>
              {t("forAll")}
            </Button>
          </DisabledReason>
        </div>
      </div>
    </div>
  );
}
