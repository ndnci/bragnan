"use client";

import { Button, SegmentedControl, Switch, TagsInput, TextInput } from "@mantine/core";
import { IconArrowBackUp, IconCheck, IconPlayerPlay, IconPlus, IconX } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import {
  useDecideFileSorting,
  useDeleteFileRule,
  useFileRules,
  useFileSorting,
  useFolders,
  usePreviewFileRule,
  useRunFileRule,
  useSaveFileRule,
  type FileRule,
  type FileRuleInput,
  type FileSorting,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { cleanExtension, EXTENSIONS, type ExtensionGroup } from "@/lib/extensions";
import { rich } from "@/lib/rich";
import { DisabledReason, InfoBadge } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { useCurrentWorkspace } from "../../WorkspaceIcon";
import { SortFilesSettings } from "../SortFilesSettings";
import { Card, Empty, useNotify } from "../ui";
import { folderPaths } from "./format";
import { MultiSelect, Select } from "../../Select";

const TYPES = ["image/", "application/pdf", "audio/", "video/", "text/"] as const;
const TYPE_KEYS: Record<string, string> = {
  "image/": "images",
  "application/pdf": "pdf",
  "audio/": "audio",
  "video/": "video",
  "text/": "text",
};
const SOURCES = ["upload", "agent", "automation", "connector", "import"] as const;

/** Files → Sorting (S-005): opt-in rules, suggestions to accept, and moves to undo. */
export function Sorting({ workspace }: { workspace?: string }) {
  const t = useTranslations("files.sorting");
  const rules = useFileRules(workspace);
  const sorting = useFileSorting(workspace);
  const folders = useFolders(workspace);
  const paths = useMemo(() => folderPaths(folders.data ?? []), [folders.data]);
  const pathOf = (id: string) => paths.find((p) => p.value === id)?.label;
  const [editing, setEditing] = useState<FileRule | "new" | null>(null);

  // How the files of a shared space are arranged is not one person's choice.
  const own = useCurrentWorkspace()?.kind === "personal";
  const open = sorting.data?.filter((a) => a.status === "suggested") ?? [];
  const history = sorting.data?.filter((a) => a.status !== "suggested") ?? [];

  return (
    <>
      {own && <SortFilesSettings />}
      {open.length > 0 && (
        <Card id="files-suggestions" title={t("suggestions")} intro={t("suggestionsIntro")}>
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("suggestions")}>
            {open.map((a) => (
              <Suggestion key={a.id} action={a} folder={pathOf(a.to_folder_id) ?? a.to_folder_name} />
            ))}
          </ul>
        </Card>
      )}

      <Card
        id="files-rules"
        title={t("rules")}
        intro={t("intro")}
        actions={
          <DisabledReason reason={paths.length === 0 ? t("needFolder") : null}>
            <Button
              size="xs"
              leftSection={<IconPlus size={14} aria-hidden="true" />}
              disabled={paths.length === 0}
              onClick={() => setEditing("new")}
            >
              {t("newRule")}
            </Button>
          </DisabledReason>
        }
      >
        {!rules.data ? null : rules.data.length === 0 ? (
          <Empty>{paths.length === 0 ? t("needFolder") : t("empty")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("rules")}>
            {rules.data.map((r) => (
              <RuleRow
                key={r.id}
                rule={r}
                folder={pathOf(r.target_folder_id) ?? ""}
                onEdit={() => setEditing(r)}
              />
            ))}
          </ul>
        )}
      </Card>
      {editing !== null && (
        <FormModal
          opened
          onClose={() => setEditing(null)}
          title={editing === "new" ? t("newRule") : t("editRule")}
        >
          <RuleForm
            rule={editing === "new" ? undefined : editing}
            workspace={workspace}
            folders={paths}
            onDone={() => setEditing(null)}
          />
        </FormModal>
      )}

      {history.length > 0 && (
        <Card id="files-sorting-history" title={t("history")}>
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("history")}>
            {history.map((a) => (
              <Past key={a.id} action={a} folder={pathOf(a.to_folder_id) ?? a.to_folder_name} />
            ))}
          </ul>
        </Card>
      )}
    </>
  );
}

/** "Name contains “invoice” · .pdf · Images · From the agent" */
function useSummary() {
  const t = useTranslations("files.sorting");
  return (r: Pick<FileRule, "name_contains" | "extensions" | "mime_prefix" | "source">) =>
    [
      r.name_contains && t("summary.contains", { text: r.name_contains }),
      r.extensions.length > 0 && r.extensions.map((e) => `.${e}`).join(", "),
      r.mime_prefix && (TYPE_KEYS[r.mime_prefix] ? t(`types.${TYPE_KEYS[r.mime_prefix]}`) : r.mime_prefix),
      r.source && t(`sources.${r.source}`),
    ]
      .filter(Boolean)
      .join(" · ");
}

function RuleRow({ rule, folder, onEdit }: { rule: FileRule; folder: string; onEdit: () => void }) {
  const tips = useTranslations("tips");
  const t = useTranslations("files.sorting");
  const notify = useNotify();
  const summary = useSummary();
  const save = useSaveFileRule();
  const run = useRunFileRule();
  const remove = useDeleteFileRule();

  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="words">
        <span className="flex flex-wrap items-center gap-2 text-sm">
          {rule.name}
          <InfoBadge
            info={t(`modesInfo.${rule.mode}`)}
            size="xs"
            variant="light"
            color={rule.mode === "move" ? "accent" : "gray"}
          >
            {t(`modes.${rule.mode}`)}
          </InfoBadge>
        </span>
        <span className="block text-xs text-muted">
          {summary(rule)} {rich.arrow()} {folder}
          {rule.add_tags.length > 0 && ` · ${rule.add_tags.map((x) => `#${x}`).join(" ")}`}
        </span>
      </div>
      <Switch
        size="xs"
        color="accent"
        checked={rule.enabled}
        aria-label={t("enabled", { name: rule.name })}
        disabled={save.isPending}
        onChange={(e) =>
          save.mutate({ ...rule, id: rule.id, enabled: e.currentTarget.checked }, { onError: notify.error })
        }
      />
      <DisabledReason info={tips("sortNow")} reason={rule.enabled ? null : t("runNeeds")}>
        <Button
          size="xs"
          variant="subtle"
          color="gray"
          leftSection={<IconPlayerPlay size={14} aria-hidden="true" />}
          loading={run.isPending}
          disabled={!rule.enabled}
          onClick={() =>
            run.mutate(rule.id, {
              onSuccess: (r) => notify.saved(t("ran", { moved: r.moved, suggested: r.suggested })),
              onError: notify.error,
            })
          }
        >
          {t("run")}
        </Button>
      </DisabledReason>
      <Button size="xs" variant="subtle" color="gray" onClick={onEdit}>
        {t("edit")}
      </Button>
      <Button
        size="xs"
        variant="subtle"
        color="red"
        loading={remove.isPending}
        onClick={async () => {
          if (
            await confirmAction({
              message: t("deleteConfirm", { name: rule.name }),
              confirmLabel: t("delete"),
            })
          ) {
            remove.mutate(rule.id, { onError: notify.error });
          }
        }}
      >
        {t("delete")}
      </Button>
    </li>
  );
}

function RuleForm({
  rule,
  workspace,
  folders,
  onDone,
}: {
  rule?: FileRule;
  workspace?: string;
  folders: { value: string; label: string }[];
  onDone: () => void;
}) {
  const t = useTranslations("files.sorting");
  const tc = useTranslations();
  const notify = useNotify();
  const save = useSaveFileRule();
  const preview = usePreviewFileRule();
  const [form, setForm] = useState<FileRuleInput>(
    rule ?? {
      workspace_id: workspace,
      name: "",
      enabled: true,
      mode: "suggest",
      name_contains: "",
      extensions: [],
      mime_prefix: null,
      source: null,
      target_folder_id: "",
      add_tags: [],
    },
  );
  const errors = fieldErrors(save.error ?? preview.error, tc);
  const set = (patch: Partial<FileRuleInput>) => {
    setForm({ ...form, ...patch });
    preview.reset();
  };
  const typeOptions = [
    { value: "", label: t("types.any") },
    ...TYPES.map((v) => ({ value: v, label: t(`types.${TYPE_KEYS[v]}`) })),
    ...(form.mime_prefix && !TYPE_KEYS[form.mime_prefix]
      ? [{ value: form.mime_prefix, label: form.mime_prefix }]
      : []),
  ];
  const body = (): FileRuleInput => ({
    ...form,
    workspace_id: workspace,
    name_contains: form.name_contains?.trim() || null,
    mime_prefix: form.mime_prefix || null,
    source: form.source || null,
  });
  const p = preview.data;

  return (
    <form
      className="flex flex-col gap-3"
      aria-label={rule ? t("editRule") : t("newRule")}
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate(
          { ...body(), id: rule?.id },
          {
            onSuccess: () => {
              notify.saved();
              onDone();
            },
            onError: notify.error,
          },
        );
      }}
    >
      <TextInput
        data-autofocus
        label={t("fields.name")}
        placeholder={t("fields.namePlaceholder")}
        value={form.name}
        onChange={(e) => set({ name: e.currentTarget.value })}
        required
        error={errors.name}
      />
      <fieldset className="m-0 flex flex-col gap-3 border-0 p-0">
        <legend className="mb-1 p-0 text-sm font-medium">{t("fields.when")}</legend>
        {errors.conditions && <Notice role="alert">{errors.conditions}</Notice>}
        <div className="grid gap-3 sm:grid-cols-2">
          <TextInput
            label={t("fields.contains")}
            value={form.name_contains ?? ""}
            onChange={(e) => set({ name_contains: e.currentTarget.value })}
            error={errors.name_contains}
          />
          <MultiSelect
            label={t("fields.extensions")}
            placeholder={t("fields.extensionsPlaceholder")}
            data={Object.entries(EXTENSIONS).map(([group, list]) => ({
              group: t(`extensionGroups.${group as ExtensionGroup}`),
              items: list.map((e) => ({ value: e, label: e })),
            }))}
            creatable
            value={form.extensions ?? []}
            onChange={(v) => set({ extensions: [...new Set(v.map(cleanExtension))].filter(Boolean) })}
            error={errors.extensions}
          />
          <Select
            label={t("fields.type")}
            data={typeOptions}
            value={form.mime_prefix ?? ""}
            onChange={(v) => set({ mime_prefix: v || null })}
            allowDeselect={false}
            error={errors.mime_prefix}
          />
          <Select
            label={t("fields.source")}
            data={[
              { value: "", label: t("sources.any") },
              ...SOURCES.map((s) => ({ value: s, label: t(`sources.${s}`) })),
            ]}
            value={form.source ?? ""}
            onChange={(v) => set({ source: v || null })}
            allowDeselect={false}
            error={errors.source}
          />
        </div>
      </fieldset>
      <fieldset className="m-0 flex flex-col gap-3 border-0 p-0">
        <legend className="mb-1 p-0 text-sm font-medium">{t("fields.then")}</legend>
        <div className="grid gap-3 sm:grid-cols-2">
          <Select
            label={t("fields.folder")}
            data={folders}
            value={form.target_folder_id || null}
            onChange={(v) => set({ target_folder_id: v ?? "" })}
            required
            error={errors.target_folder_id}
          />
          <TagsInput
            label={t("fields.tags")}
            value={form.add_tags ?? []}
            onChange={(v) => set({ add_tags: v })}
            error={errors.add_tags}
          />
        </div>
        <SegmentedControl
          size="xs"
          className="self-start"
          value={form.mode ?? "suggest"}
          onChange={(v) => set({ mode: v as FileRuleInput["mode"] })}
          data={[
            { value: "suggest", label: t("modes.suggest") },
            { value: "move", label: t("modes.move") },
          ]}
          aria-label={t("fields.mode")}
        />
        <p className="m-0 text-xs text-muted">{t(`modeHelp.${form.mode ?? "suggest"}`)}</p>
      </fieldset>

      {p && (
        <div role="status" className="rounded-xl border border-line px-3 py-2 text-xs">
          <p className="m-0">{t("preview.matches", { count: p.total })}</p>
          {p.files.length > 0 && (
            <ul className="m-0 mt-1 flex list-none flex-col gap-1 p-0 text-muted">
              {p.files.slice(0, 10).map((f) => (
                <li key={f.file_id}>
                  {f.name}
                  {f.duplicate_of && ` · ${t("preview.duplicate")}`}
                </li>
              ))}
              {p.total > 10 && <li>{t("preview.more", { count: p.total - 10 })}</li>}
            </ul>
          )}
        </div>
      )}

      <FormActions onCancel={onDone}>
        <DisabledReason reason={form.target_folder_id ? null : t("checkNeeds")}>
          <Button
            variant="light"
            loading={preview.isPending}
            disabled={!form.target_folder_id}
            onClick={() => preview.mutate(body())}
          >
            {t("check")}
          </Button>
        </DisabledReason>
        <Button type="submit" loading={save.isPending}>
          {t("save")}
        </Button>
      </FormActions>
    </form>
  );
}

function Suggestion({ action: a, folder }: { action: FileSorting; folder: string }) {
  const t = useTranslations("files.sorting");
  const notify = useNotify();
  const decide = useDecideFileSorting();
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="words">
        <span className="block truncate text-sm">{t("moveTo", { file: a.file_name, folder })}</span>
        <span className="block text-xs text-muted">
          {t("byRule", { rule: a.rule_name })}
          {a.added_tags.length > 0 && ` · ${a.added_tags.map((x) => `#${x}`).join(" ")}`}
        </span>
        {a.duplicate_of && (
          <span className="block text-xs text-amber-700 dark:text-amber-400">
            {t("duplicate", { name: a.duplicate_name ?? "" })}
          </span>
        )}
      </div>
      <Button
        size="xs"
        variant="light"
        color="accent"
        leftSection={<IconCheck size={14} aria-hidden="true" />}
        loading={decide.isPending && decide.variables?.decision === "accept"}
        disabled={decide.isPending}
        onClick={() => decide.mutate({ id: a.id, decision: "accept" }, { onError: notify.error })}
      >
        {t("accept")}
      </Button>
      <Button
        size="xs"
        variant="subtle"
        color="gray"
        leftSection={<IconX size={14} aria-hidden="true" />}
        loading={decide.isPending && decide.variables?.decision === "dismiss"}
        disabled={decide.isPending}
        onClick={() => decide.mutate({ id: a.id, decision: "dismiss" }, { onError: notify.error })}
      >
        {t("dismiss")}
      </Button>
    </li>
  );
}

function Past({ action: a, folder }: { action: FileSorting; folder: string }) {
  const t = useTranslations("files.sorting");
  const format = useFormatter();
  const notify = useNotify();
  const decide = useDecideFileSorting();
  const when = a.decided_at ?? a.created_at;
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="words">
        <span className="block truncate text-sm">
          {t.rich("movedTo", { ...rich, file: a.file_name, folder })}
        </span>
        <span className="block text-xs text-muted">
          {t("byRule", { rule: a.rule_name })} ·{" "}
          {format.dateTime(new Date(when), { dateStyle: "medium", timeStyle: "short" })}
        </span>
      </div>
      <InfoBadge
        info={t(`statusInfo.${a.status}`)}
        size="sm"
        variant="light"
        color={a.status === "applied" ? "accent" : "gray"}
      >
        {t(`status.${a.status}`)}
      </InfoBadge>
      {a.status === "applied" && (
        <Button
          size="xs"
          variant="subtle"
          color="gray"
          leftSection={<IconArrowBackUp size={14} aria-hidden="true" />}
          loading={decide.isPending}
          onClick={() =>
            decide.mutate(
              { id: a.id, decision: "undo" },
              { onSuccess: () => notify.saved(t("undone")), onError: notify.error },
            )
          }
        >
          {t("undo")}
        </Button>
      )}
    </li>
  );
}
