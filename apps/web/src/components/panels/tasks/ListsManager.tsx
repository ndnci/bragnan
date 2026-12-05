"use client";

import { ActionIcon, Badge, Button, Select, TextInput } from "@mantine/core";
import { IconArchive, IconArchiveOff, IconTrash, IconX } from "@tabler/icons-react";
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
import { Card, Empty, useNotify } from "../ui";
import { COLORS, mantineColor } from "./meta";

/** Lists, projects and labels. Deleting a list sends its tasks back to the inbox. */
export function ListsManager({ onClose }: { onClose: () => void }) {
  const t = useTranslations("tasks");
  const tc = useTranslations("common");
  return (
    <Card
      id="lists-manager-title"
      title={t("lists.title")}
      intro={t("lists.intro")}
      actions={
        <ActionIcon variant="subtle" color="gray" aria-label={tc("close")} onClick={onClose}>
          <IconX size={16} />
        </ActionIcon>
      }
    >
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        <Lists />
        <Labels />
      </div>
    </Card>
  );
}

function ColorSelect({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const t = useTranslations("tasks");
  return (
    <Select
      className="w-[110px]"
      size="xs"
      label={t("lists.color")}
      data={COLORS.map((c) => ({ value: c, label: t(`colors.${c}`) }))}
      value={value}
      allowDeselect={false}
      onChange={(v) => onChange(v ?? "grey")}
    />
  );
}

function Lists() {
  const t = useTranslations("tasks");
  const lists = useTaskLists(true);
  const create = useCreateTaskList();
  const update = useUpdateTaskList();
  const remove = useDeleteTaskList();
  const notify = useNotify();
  const errs = fieldErrors(create.error, useTranslations());
  const [name, setName] = useState("");
  const [kind, setKind] = useState<"list" | "project">("list");
  const [color, setColor] = useState("violet");
  const [confirm, setConfirm] = useState<string | null>(null);
  return (
    <div className="flex flex-col gap-3">
      <h4 className="m-0 text-[13px] font-semibold">{t("lists.lists")}</h4>
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          create.mutate(
            { name: name.trim(), kind, color },
            { onError: notify.error, onSuccess: () => setName("") },
          );
        }}
      >
        <TextInput
          className="min-w-0 flex-1"
          size="xs"
          label={t("lists.name")}
          value={name}
          maxLength={120}
          error={errs.name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <Select
          className="w-[110px]"
          size="xs"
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
        <Button type="submit" size="compact-sm" mb={2} disabled={!name.trim()} loading={create.isPending}>
          {t("add")}
        </Button>
      </form>
      {!lists.data || lists.data.length === 0 ? (
        <Empty>{t("lists.none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {lists.data.map((l) => (
            <li
              key={l.id}
              className="flex items-center gap-2 rounded-xl border border-line bg-surface px-3 py-2"
            >
              <Badge size="xs" variant="dot" color={mantineColor(l.color)}>
                {t(`lists.kinds.${l.kind}`)}
              </Badge>
              <span className={`min-w-0 flex-1 truncate text-sm ${l.archived_at ? "text-muted" : ""}`}>
                {l.name}
                {l.archived_at && ` · ${t("lists.archived")}`}
              </span>
              <span className="text-[11px] text-muted">{t("lists.open", { count: l.open_tasks })}</span>
              {l.can_edit && (
                <>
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
                    <ActionIcon
                      variant="subtle"
                      color="gray"
                      aria-label={t("lists.delete", { name: l.name })}
                      onClick={() => setConfirm(l.id)}
                    >
                      <IconTrash size={16} />
                    </ActionIcon>
                  )}
                </>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function Labels() {
  const t = useTranslations("tasks");
  const labels = useTaskLabels();
  const create = useCreateTaskLabel();
  const remove = useDeleteTaskLabel();
  const notify = useNotify();
  const errs = fieldErrors(create.error, useTranslations());
  const [name, setName] = useState("");
  const [color, setColor] = useState("grey");
  return (
    <div className="flex flex-col gap-3">
      <h4 className="m-0 text-[13px] font-semibold">{t("labels.title")}</h4>
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          create.mutate(
            { name: name.trim(), color },
            { onError: notify.error, onSuccess: () => setName("") },
          );
        }}
      >
        <TextInput
          className="min-w-0 flex-1"
          size="xs"
          label={t("labels.name")}
          value={name}
          maxLength={60}
          error={errs.name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <ColorSelect value={color} onChange={setColor} />
        <Button type="submit" size="compact-sm" mb={2} disabled={!name.trim()} loading={create.isPending}>
          {t("add")}
        </Button>
      </form>
      {!labels.data || labels.data.length === 0 ? (
        <Empty>{t("labels.none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-wrap gap-2 p-0">
          {labels.data.map((l) => (
            <li key={l.id}>
              <Badge
                variant="dot"
                color={mantineColor(l.color)}
                rightSection={
                  <ActionIcon
                    size="xs"
                    variant="transparent"
                    color="gray"
                    aria-label={t("labels.delete", { name: l.name })}
                    onClick={() => remove.mutate(l.id, { onError: notify.error })}
                  >
                    <IconX size={10} />
                  </ActionIcon>
                }
              >
                {l.name} · {l.tasks}
              </Badge>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
