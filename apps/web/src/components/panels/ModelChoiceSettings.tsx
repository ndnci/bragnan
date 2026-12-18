"use client";

import { Button, Radio, Switch, TagsInput } from "@mantine/core";
import { IconPencil } from "@tabler/icons-react";
import type { Schemas } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useId, useMemo, useState, type FormEvent } from "react";
import {
  useModelSettings,
  useProviderName,
  useProviders,
  useSetCodeOnPerformance,
  useSetInstanceModelChoice,
  useSetWorkspaceModelChoice,
  useWorkspaceModelChoice,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { modelSuggestions } from "@/lib/modelChoice";
import type { WorkspaceLook } from "@/lib/workspaces";
import { DisabledReason, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { useWorkspaceLabel } from "../WorkspaceIcon";
import { PanelSkeleton, useNotify } from "./ui";

type Policy = Schemas["ModelChoicePolicyDto"];

const MODES = ["off", "all", "list"] as const;
const MAX_MODELS = 200;

/** Model names the providers this person sees offer, by provider, to suggest while typing a list. */
function useModelSuggestions() {
  const providers = useProviders();
  const name = useProviderName();
  return useMemo(() => modelSuggestions(providers.data ?? [], name), [providers.data, name]);
}

/** Who may choose a model per message, and from which models (ADR-0076). */
function PolicyFields({
  policy,
  onChange,
  errors,
}: {
  policy: Policy;
  onChange: (p: Policy) => void;
  errors: Record<string, string>;
}) {
  const t = useTranslations("modelChoice.admin");
  const suggestions = useModelSuggestions();
  const models = policy.models ?? [];
  return (
    <>
      <Radio.Group
        label={t("mode")}
        value={policy.mode}
        error={errors.mode}
        onChange={(mode) => onChange({ ...policy, mode })}
      >
        <div className="mt-2 flex flex-col gap-2">
          {MODES.map((m) => (
            <Radio key={m} value={m} label={t(`modes.${m}`)} />
          ))}
        </div>
      </Radio.Group>
      {policy.mode === "list" && (
        <TagsInput
          label={t("models")}
          description={t("modelsHint")}
          value={models}
          data={suggestions}
          maxTags={MAX_MODELS}
          maxDropdownHeight={280}
          comboboxProps={{ withinPortal: true }}
          clearable
          error={errors.models}
          onChange={(m) => onChange({ ...policy, models: m })}
        />
      )}
    </>
  );
}

const incomplete = (p: Policy) => p.mode === "list" && (p.models ?? []).length === 0;

/** Administration, Shared models: the instance's choice policy and the code setting. */
export function ModelChoiceAdmin() {
  const t = useTranslations("modelChoice.admin");
  const tc = useTranslations();
  const settings = useModelSettings();
  const save = useSetInstanceModelChoice();
  const setCode = useSetCodeOnPerformance();
  const notify = useNotify();
  const titleId = useId();
  const [draft, setDraft] = useState<Policy | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  if (!settings.data) return <PanelSkeleton />;
  const saved = settings.data.choice;
  const policy = draft ?? saved;
  const changed =
    policy.mode !== saved.mode || (policy.models ?? []).join("\n") !== (saved.models ?? []).join("\n");

  const submit = (e: FormEvent) => {
    e.preventDefault();
    setErrors({});
    save.mutate(
      { mode: policy.mode, models: policy.mode === "list" ? (policy.models ?? []) : [] },
      {
        onSuccess: () => {
          setDraft(null);
          notify.saved();
        },
        onError: (err) => {
          const f = fieldErrors(err, tc);
          setErrors(f);
          if (Object.keys(f).length === 0) notify.error(err);
        },
      },
    );
  };

  return (
    <section
      className="flex flex-col gap-4 rounded-2xl border border-line bg-bg p-4"
      aria-labelledby={titleId}
      data-testid="model-choice-admin"
    >
      <div>
        <h3 id={titleId} className="m-0 text-sm font-semibold">
          {t("title")}
        </h3>
        <p className="m-0 mt-1 text-sm text-muted">{t("intro")}</p>
      </div>
      <form className="flex flex-col gap-3" onSubmit={submit}>
        <PolicyFields policy={policy} onChange={setDraft} errors={errors} />
        <div className="flex justify-end">
          <SubmitButton
            loading={save.isPending}
            disabled={!changed || incomplete(policy)}
            reason={incomplete(policy) ? t("modelsRequired") : tc("common.nothingChanged")}
          >
            {t("save")}
          </SubmitButton>
        </div>
      </form>
      <DisabledReason reason={settings.data.performance_configured ? null : t("codeUnavailable")}>
        <Switch
          label={t("code")}
          description={t("codeHint")}
          checked={settings.data.code_on_performance}
          disabled={!settings.data.performance_configured || setCode.isPending}
          onChange={(e) =>
            setCode.mutate(e.currentTarget.checked, {
              onSuccess: () => notify.saved(),
              onError: notify.error,
            })
          }
        />
      </DisabledReason>
    </section>
  );
}

/** A shared space's choice policy, in its card (People): read by members, changed by managers. */
export function WorkspaceModelChoice({ workspace }: { workspace: WorkspaceLook }) {
  const t = useTranslations("modelChoice.workspace");
  const tw = useTranslations("workspaces");
  const label = useWorkspaceLabel();
  const choice = useWorkspaceModelChoice(workspace.id);
  const [editing, setEditing] = useState(false);
  if (!choice.data) return null;
  const { choice: policy, can_manage } = choice.data;
  const summary =
    policy.mode === "list"
      ? t("summary.list", { count: (policy.models ?? []).length })
      : t(`summary.${policy.mode === "all" ? "all" : "off"}`);
  const name = label(workspace);
  return (
    <div className="flex flex-wrap items-center gap-2 border-t border-line pt-2 text-sm">
      <span className="min-w-0 flex-1">
        <span className="font-medium">{t("title")}</span>
        <span className="text-muted"> · {summary}</span>
        <span className="block text-xs text-muted">{t("info")}</span>
      </span>
      <DisabledReason reason={can_manage ? null : tw("onlyManagers")}>
        <Button
          size="compact-xs"
          variant="subtle"
          color="gray"
          leftSection={<IconPencil size={14} aria-hidden="true" />}
          aria-label={t("editLabel", { name })}
          disabled={!can_manage}
          onClick={() => setEditing(true)}
        >
          {t("edit")}
        </Button>
      </DisabledReason>
      <FormModal opened={editing} onClose={() => setEditing(false)} title={t("editWho", { name })} size="md">
        <WorkspaceChoiceForm workspace={workspace.id} saved={policy} onDone={() => setEditing(false)} />
      </FormModal>
    </div>
  );
}

function WorkspaceChoiceForm({
  workspace,
  saved,
  onDone,
}: {
  workspace: string;
  saved: Policy;
  onDone: () => void;
}) {
  const t = useTranslations("modelChoice.admin");
  const tc = useTranslations();
  const save = useSetWorkspaceModelChoice(workspace);
  const notify = useNotify();
  const [policy, setPolicy] = useState<Policy>(saved);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setErrors({});
    save.mutate(
      { mode: policy.mode, models: policy.mode === "list" ? (policy.models ?? []) : [] },
      {
        onSuccess: () => {
          notify.saved();
          onDone();
        },
        onError: (err) => {
          const f = fieldErrors(err, tc);
          setErrors(f);
          if (Object.keys(f).length === 0) notify.warn(errorMessage(err, tc));
        },
      },
    );
  };
  return (
    <form className="flex flex-col gap-3" onSubmit={submit}>
      <PolicyFields policy={policy} onChange={setPolicy} errors={errors} />
      <FormActions onCancel={onDone}>
        <SubmitButton loading={save.isPending} disabled={incomplete(policy)} reason={t("modelsRequired")}>
          {t("save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
