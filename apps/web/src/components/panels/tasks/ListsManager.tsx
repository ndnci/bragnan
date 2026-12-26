"use client";

import { ActionIcon, Button, ColorSwatch, TextInput, Tooltip } from "@mantine/core";
import { IconArchive, IconArchiveOff, IconPlus, IconTrash, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  useCreateTaskLabel,
  useCreateTaskList,
  useDeleteTaskLabel,
  useDeleteTaskList,
  useTaskLabels,
  useTaskLists,
  useUpdateTaskList,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { InfoBadge, SubmitButton, WordBadge } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Empty, useNotify } from "../ui";
import { COLORS, mantineColor } from "./meta";
import { Select } from "../../Select";

/** Lists, projects and labels. Deleting a list sends its tasks back to the inbox. */
export function ListsManager({ opened, onClose }: { opened: boolean; onClose: () => void }) {
  const t = useTranslations("tasks");
  return (
    <FormModal opened={opened} onClose={onClose} title={t("lists.title")} size="xl">
      <p className="m-0 mb-4 text-xs text-muted">{t("lists.intro")}</p>
      <div className="grid grid-cols-1 gap-6 md:grid-cols-2">
        <Lists />
        <Labels />
      </div>
    </FormModal>
  );
}

export function ColorSelect({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const t = useTranslations("tasks");
  return (
    <Select
      label={t("lists.color")}
      data={COLORS.map((c) => ({
        value: c,
        label: t(`colors.${c}`),
        icon: (
          <ColorSwatch
            color={`var(--mantine-color-${mantineColor(c)}-6)`}
            size={12}
            withShadow={false}
            aria-hidden="true"
          />
        ),
      }))}
      value={value}
      allowDeselect={false}
      onChange={(v) => onChange(v ?? "grey")}
    />
  );
}

function Lists() {
  const t = useTranslations("tasks");
  const lists = useTaskLists(true);
  const update = useUpdateTaskList();
  const remove = useDeleteTaskList();
  const notify = useNotify();
  const [adding, setAdding] = useState(false);
  const [confirm, setConfirm] = useState<string | null>(null);
  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center justify-between gap-2">
        <h4 className="m-0 text-[13px] font-semibold">{t("lists.lists")}</h4>
        <Button
          size="compact-sm"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() => setAdding(true)}
        >
          {t("lists.new")}
        </Button>
      </div>
      {!lists.data || lists.data.length === 0 ? (
        <Empty>{t("lists.none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {lists.data.map((l) => (
            <li
              key={l.id}
              className="flex items-center gap-2 rounded-xl border border-line bg-surface px-3 py-2"
            >
              <InfoBadge
                info={t(`lists.kindsInfo.${l.kind}`)}
                size="xs"
                variant="dot"
                color={mantineColor(l.color)}
              >
                {t(`lists.kinds.${l.kind}`)}
              </InfoBadge>
              <span className={`min-w-0 flex-1 truncate text-sm ${l.archived_at ? "text-muted" : ""}`}>
                {l.name}
                {l.archived_at && ` · ${t("lists.archived")}`}
              </span>
              <span className="text-[11px] text-muted">{t("lists.open", { count: l.open_tasks })}</span>
              {l.can_edit && (
                <>
                  <Tooltip label={l.archived_at ? t("lists.unarchive") : t("lists.archive")}>
                    <ActionIcon
                      variant="subtle"
                      color="gray"
                      aria-label={l.archived_at ? t("lists.unarchive") : t("lists.archive")}
                      onClick={() =>
                        update.mutate({ id: l.id, archived: !l.archived_at }, { onError: notify.error })
                      }
                    >
                      {l.archived_at ? <IconArchiveOff size={16} /> : <IconArchive size={16} />}
                    </ActionIcon>
                  </Tooltip>
                  {confirm === l.id ? (
                    <Button
                      size="compact-xs"
                      color="red"
                      loading={remove.isPending}
                      onClick={() =>
                        remove.mutate(l.id, { onError: notify.error, onSettled: () => setConfirm(null) })
                      }
                    >
                      {t("lists.confirmDelete")}
                    </Button>
                  ) : (
                    <Tooltip label={t("lists.delete", { name: l.name })}>
                      <ActionIcon
                        variant="subtle"
                        color="gray"
                        aria-label={t("lists.delete", { name: l.name })}
                        onClick={() => setConfirm(l.id)}
                      >
                        <IconTrash size={16} />
                      </ActionIcon>
                    </Tooltip>
                  )}
                </>
              )}
            </li>
          ))}
        </ul>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("lists.new")} size="md">
        <NewList onDone={() => setAdding(false)} />
      </FormModal>
    </div>
  );
}

function Labels() {
  const t = useTranslations("tasks");
  const labels = useTaskLabels();
  const remove = useDeleteTaskLabel();
  const notify = useNotify();
  const [adding, setAdding] = useState(false);
  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center justify-between gap-2">
        <h4 className="m-0 text-[13px] font-semibold">{t("labels.title")}</h4>
        <Button
          size="compact-sm"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() => setAdding(true)}
        >
          {t("labels.new")}
        </Button>
      </div>
      {!labels.data || labels.data.length === 0 ? (
        <Empty>{t("labels.none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-wrap gap-2 p-0">
          {labels.data.map((l) => (
            <li key={l.id}>
              <WordBadge
                variant="dot"
                color={mantineColor(l.color)}
                rightSection={
                  <Tooltip label={t("labels.delete", { name: l.name })}>
                    <ActionIcon
                      size="xs"
                      variant="transparent"
                      color="gray"
                      aria-label={t("labels.delete", { name: l.name })}
                      onClick={() => remove.mutate(l.id, { onError: notify.error })}
                    >
                      <IconX size={10} />
                    </ActionIcon>
                  </Tooltip>
                }
              >
                {l.name} · {l.tasks}
              </WordBadge>
            </li>
          ))}
        </ul>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("labels.new")} size="md">
        <NewLabel onDone={() => setAdding(false)} />
      </FormModal>
    </div>
  );
}

/** Makes one, in `workspace` or in the person's own; `onDone` gets it once it is made. */
export function NewList({
  name: typed = "",
  workspace,
  onDone,
}: {
  name?: string;
  workspace?: string;
  onDone: (made?: string) => void;
}) {
  const t = useTranslations("tasks");
  const create = useCreateTaskList();
  const notify = useNotify();
  const errs = fieldErrors(create.error, useTranslations());
  const [name, setName] = useState(typed);
  const [kind, setKind] = useState<"list" | "project">("list");
  const [color, setColor] = useState("violet");
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("lists.new")}
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate(
          { name: name.trim(), kind, color, workspace_id: workspace },
          {
            onError: notify.error,
            onSuccess: (made) => {
              notify.saved();
              onDone(made.id);
            },
          },
        );
      }}
    >
      <TextInput
        data-autofocus
        label={t("lists.name")}
        value={name}
        maxLength={120}
        error={errs.name}
        onChange={(e) => setName(e.currentTarget.value)}
      />
      <div className="grid grid-cols-2 gap-3">
        <Select
          label={t("lists.kind")}
          data={[
            { value: "list", label: t("lists.kinds.list") },
            { value: "project", label: t("lists.kinds.project") },
          ]}
          value={kind}
          allowDeselect={false}
          onChange={(v) => setKind((v as "list" | "project") ?? "list")}
        />
        <ColorSelect value={color} onChange={setColor} />
      </div>
      <FormActions onCancel={() => onDone()}>
        <SubmitButton disabled={!name.trim()} loading={create.isPending}>
          {t("add")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Makes one, in `workspace` or in the person's own; `onDone` gets it once it is made. */
export function NewLabel({
  name: typed = "",
  workspace,
  onDone,
}: {
  name?: string;
  workspace?: string;
  onDone: (made?: string) => void;
}) {
  const t = useTranslations("tasks");
  const create = useCreateTaskLabel();
  const notify = useNotify();
  const errs = fieldErrors(create.error, useTranslations());
  const [name, setName] = useState(typed);
  const [color, setColor] = useState("grey");
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("labels.new")}
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate(
          { name: name.trim(), color, workspace_id: workspace },
          {
            onError: notify.error,
            onSuccess: (made) => {
              notify.saved();
              onDone(made.id);
            },
          },
        );
      }}
    >
      <TextInput
        data-autofocus
        label={t("labels.name")}
        value={name}
        maxLength={60}
        error={errs.name}
        onChange={(e) => setName(e.currentTarget.value)}
      />
      <ColorSelect value={color} onChange={setColor} />
      <FormActions onCancel={() => onDone()}>
        <SubmitButton disabled={!name.trim()} loading={create.isPending}>
          {t("add")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
