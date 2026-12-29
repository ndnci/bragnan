"use client";

import { ActionIcon, Button, Menu, TextInput, Tooltip } from "@mantine/core";
import { IconDeviceFloppy, IconDots, IconPencil, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/lib/confirm";
import { fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { useCreateView, useDeleteView, useUpdateView, type TableDetail, type View } from "@/lib/tables";
import { SubmitButton, Explained } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { useNotify } from "../ui";
import { LOOK_ICONS } from "./kinds";
import type { Viewing } from "./useView";

/** The views of a table, and what keeps the one on screen: its filters, its order, its columns. */
export function ViewTabs({
  table,
  view,
  viewing,
}: {
  table: TableDetail;
  view: View | undefined;
  viewing: Viewing;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("tables");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const update = useUpdateView(table.id);
  const remove = useDeleteView(table.id);
  const notify = useNotify();
  const [naming, setNaming] = useState<"new" | "rename" | null>(null);
  if (table.views.length === 0 && !viewing.changed) return null;

  const askDelete = async () => {
    if (!view) return;
    const yes = await confirmAction({
      message: t("views.deleteConfirm", { name: view.name }),
      confirmLabel: tc("common.delete"),
    });
    if (yes)
      remove.mutate(view.id, {
        onError: notify.error,
        onSuccess: () => go({ panel: "tables", table: table.id }),
      });
  };
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      {table.views.length > 0 && (
        <div
          data-views
          className="flex flex-wrap items-center gap-1.5"
          role="group"
          aria-label={t("views.title")}
        >
          {[undefined, ...table.views].map((v) => {
            const on = v?.id === view?.id;
            const Icon = LOOK_ICONS[v?.kind ?? "grid"];
            return (
              <Button
                key={v?.id ?? "all"}
                size="compact-sm"
                variant={on ? "light" : "subtle"}
                color={on ? "accent" : "gray"}
                aria-pressed={on}
                leftSection={<Icon size={14} aria-hidden="true" />}
                onClick={() => go({ panel: "tables", table: table.id, view: v?.id })}
              >
                <span dir="auto">{v?.name ?? t("views.all")}</span>
              </Button>
            );
          })}
        </div>
      )}
      {view && table.can_edit && (
        <Menu position="bottom-start" withinPortal>
          <Tooltip label={t("views.more", { name: view.name })}>
            <Menu.Target>
              <ActionIcon
                variant="subtle"
                color="gray"
                size="sm"
                aria-label={t("views.more", { name: view.name })}
              >
                <IconDots size={15} aria-hidden="true" />
              </ActionIcon>
            </Menu.Target>
          </Tooltip>
          <Menu.Dropdown>
            <Menu.Item
              leftSection={<IconPencil size={14} aria-hidden="true" />}
              onClick={() => setNaming("rename")}
            >
              {t("views.rename")}
            </Menu.Item>
            <Menu.Item
              color="red"
              leftSection={<IconTrash size={14} aria-hidden="true" />}
              onClick={() => void askDelete()}
            >
              {t("views.delete")}
            </Menu.Item>
          </Menu.Dropdown>
        </Menu>
      )}
      {viewing.changed && (
        <span className="ms-auto flex flex-wrap items-center gap-1.5">
          <Explained info={tips("view.reset")}>
            <Button size="compact-sm" variant="subtle" color="gray" onClick={viewing.forget}>
              {t("views.reset")}
            </Button>
          </Explained>
          {table.can_edit && view && (
            <Explained info={tips("view.save")}>
              <Button
                size="compact-sm"
                variant="light"
                loading={update.isPending}
                leftSection={<IconDeviceFloppy size={14} aria-hidden="true" />}
                onClick={() =>
                  update.mutate(
                    { view: view.id, kind: viewing.kind, config: viewing.config },
                    {
                      onError: notify.error,
                      onSuccess: () => {
                        notify.saved();
                        viewing.forget();
                      },
                    },
                  )
                }
              >
                {t("views.save", { name: view.name })}
              </Button>
            </Explained>
          )}
          {table.can_edit && (
            <Explained info={tips("view.saveAs")}>
              <Button
                size="compact-sm"
                variant="light"
                leftSection={<IconDeviceFloppy size={14} aria-hidden="true" />}
                onClick={() => setNaming("new")}
              >
                {t("views.keep")}
              </Button>
            </Explained>
          )}
        </span>
      )}
      {naming && (
        <NameView
          table={table}
          view={naming === "rename" ? view : undefined}
          viewing={viewing}
          onClose={() => setNaming(null)}
        />
      )}
    </div>
  );
}

function NameView({
  table,
  view,
  viewing,
  onClose,
}: {
  table: TableDetail;
  /** The one that is renamed; without it, what is on screen becomes a new one. */
  view: View | undefined;
  viewing: Viewing;
  onClose: () => void;
}) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const create = useCreateView(table.id);
  const update = useUpdateView(table.id);
  const notify = useNotify();
  const [name, setName] = useState(view?.name ?? "");
  const errors = fieldErrors(view ? update.error : create.error, tc);
  return (
    <FormModal opened onClose={onClose} title={view ? t("views.rename") : t("views.keep")} size="sm">
      <form
        className="flex flex-col gap-4"
        aria-label={t("views.name")}
        onSubmit={(e) => {
          e.preventDefault();
          if (view)
            update.mutate(
              { view: view.id, name: name.trim() },
              { onError: notify.error, onSuccess: onClose },
            );
          else
            create.mutate(
              { name: name.trim(), kind: viewing.kind, config: viewing.config },
              {
                onError: notify.error,
                onSuccess: (made) => {
                  onClose();
                  viewing.forget();
                  go({ panel: "tables", table: table.id, view: made.id });
                },
              },
            );
        }}
      >
        <TextInput
          data-autofocus
          label={t("views.name")}
          placeholder={t("views.nameExample")}
          description={view ? undefined : t("views.keepAbout")}
          required
          maxLength={80}
          value={name}
          error={errors.name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <FormActions onCancel={onClose}>
          <SubmitButton disabled={!name.trim()} loading={create.isPending || update.isPending}>
            {tc("common.save")}
          </SubmitButton>
        </FormActions>
      </form>
    </FormModal>
  );
}
