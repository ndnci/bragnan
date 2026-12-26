"use client";

import { Alert, Textarea, TextInput, UnstyledButton } from "@mantine/core";
import { IconSparkles, IconTable } from "@tabler/icons-react";
import { useLocale, useMessages, useTranslations } from "next-intl";
import { useState } from "react";
import { useBudgets, useMe } from "@/lib/api";
import { useCan } from "@/lib/access";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import {
  useCreateTable,
  useUpdateTable,
  type DataTable,
  type FieldRequest,
  type TableRequest,
} from "@/lib/tables";
import { pickWorkspace, SYMBOLS, useChosenWorkspace } from "@/lib/workspaces";
import { SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Select } from "../../Select";
import { useWorkspaceLabel } from "../../WorkspaceIcon";
import { Tile } from "../AvatarSettings";
import { ColorSelect } from "../tasks/ListsManager";
import { mantineColor } from "../tasks/meta";
import { useNotify } from "../ui";
import { TEMPLATES, type TemplateId } from "./templates";

/** The mark of a table: its symbol, in its colour. */
export function TableMark({ table, size = 36 }: { table: Pick<DataTable, "icon" | "color">; size?: number }) {
  const Icon = (table.icon && SYMBOLS[table.icon]) || IconTable;
  const color = mantineColor(table.color);
  return (
    <span
      className="grid shrink-0 place-items-center rounded-xl"
      style={{
        width: size,
        height: size,
        background: `var(--mantine-color-${color}-light)`,
        color: `var(--mantine-color-${color}-light-color)`,
      }}
      aria-hidden="true"
    >
      <Icon size={size * 0.52} stroke={1.6} />
    </span>
  );
}

type TemplateWords = {
  columns: Record<string, string>;
  choices?: Record<string, Record<string, string>>;
};

/** What a template makes, in the person's words and currency. */
function useTemplate() {
  const messages = useMessages() as unknown as { tables: { templates: Record<TemplateId, TemplateWords> } };
  const currency = useBudgets().data?.currency;
  return (id: TemplateId): Pick<TableRequest, "icon" | "color" | "fields"> => {
    const { icon, color, columns } = TEMPLATES.find((x) => x.id === id)!;
    const words = messages.tables.templates[id];
    return {
      icon,
      color,
      fields: columns.map((c): FieldRequest => {
        const choices = "choices" in c ? Object.entries<string>(c.choices) : [];
        return {
          name: words.columns[c.key] ?? c.key,
          kind: c.kind,
          required: "required" in c,
          unique: "unique" in c,
          options: {
            ...(choices.length > 0 && {
              choices: choices.map(([key, of]) => ({
                id: "",
                name: words.choices?.[c.key]?.[key] ?? key,
                color: of,
              })),
            }),
            ...(c.kind === "money" && currency && { currency }),
          },
        };
      }),
    };
  };
}

/** A new table: empty, from a template, or asked of the assistant in one's own words. */
export function NewTable({ onClose }: { onClose: () => void }) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const locale = useLocale();
  const go = useUi((s) => s.go);
  const draftRequest = useUi((s) => s.draftRequest);
  const asks = useCan("ask");
  const me = useMe().data;
  const chosen = useChosenWorkspace();
  const label = useWorkspaceLabel();
  const make = useCreateTable();
  const from = useTemplate();
  const [way, setWay] = useState<TemplateId | "empty">("empty");
  const [name, setName] = useState("");
  // The name of the template, until the person writes their own.
  const [named, setNamed] = useState(false);
  const spaces = me?.workspaces ?? [];
  const [space, setSpace] = useState(() => pickWorkspace(spaces, chosen)?.id ?? null);
  const [wish, setWish] = useState("");
  const errors = fieldErrors(make.error, tc);

  const pick = (to: TemplateId | "empty") => {
    setWay(to);
    if (!named) setName(to === "empty" ? "" : t(`templates.${to}.name`));
  };
  return (
    <FormModal opened onClose={onClose} title={t("new.title")} size="xl">
      <div className="flex flex-col gap-6">
        {asks && (
          <form
            className="flex flex-col gap-2 rounded-2xl border border-line bg-surface p-4"
            aria-label={t("new.ask")}
            onSubmit={(e) => {
              e.preventDefault();
              if (wish.trim()) draftRequest(t("new.request", { wish: wish.trim() }));
            }}
          >
            <Textarea
              label={t("new.ask")}
              description={t("new.askAbout")}
              placeholder={t("new.askExample")}
              autosize
              minRows={2}
              maxRows={6}
              maxLength={2000}
              value={wish}
              onChange={(e) => setWish(e.currentTarget.value)}
            />
            <div className="flex justify-end">
              <SubmitButton
                variant="light"
                disabled={!wish.trim()}
                leftSection={<IconSparkles size={15} aria-hidden="true" />}
              >
                {t("new.askSend")}
              </SubmitButton>
            </div>
          </form>
        )}
        <form
          className="flex flex-col gap-4"
          aria-label={t("new.title")}
          onSubmit={(e) => {
            e.preventDefault();
            const body: TableRequest = {
              name: name.trim(),
              workspace_id: space,
              ...(way === "empty"
                ? { fields: [{ name: t("new.firstColumn"), kind: "text", required: true }] }
                : from(way)),
            };
            make.mutate(body, { onSuccess: (made) => go({ panel: "tables", table: made.id }) });
          }}
        >
          <fieldset className="m-0 border-0 p-0">
            <legend className="mb-2 p-0 text-sm font-medium">{t("new.from")}</legend>
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <Way on={way === "empty"} onPick={() => pick("empty")} icon={null} color="grey">
                <b className="font-medium">{t("new.empty")}</b>
                <span className="text-xs text-muted">{t("new.emptyAbout")}</span>
              </Way>
              {TEMPLATES.map((x) => (
                <Way key={x.id} on={way === x.id} onPick={() => pick(x.id)} icon={x.icon} color={x.color}>
                  <b className="font-medium">{t(`templates.${x.id}.name`)}</b>
                  <span className="text-xs text-muted">
                    {new Intl.ListFormat(locale, { type: "unit" }).format(
                      x.columns.map((c) =>
                        t(`templates.${x.id}.columns.${c.key}` as Parameters<typeof t>[0]),
                      ),
                    )}
                  </span>
                </Way>
              ))}
            </div>
          </fieldset>
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <TextInput
              label={t("name")}
              required
              maxLength={120}
              value={name}
              error={errors.name}
              onChange={(e) => {
                setName(e.currentTarget.value);
                setNamed(true);
              }}
            />
            {spaces.length > 1 && (
              <Select
                label={t("new.space")}
                description={t("new.spaceAbout")}
                inputWrapperOrder={["label", "input", "description", "error"]}
                allowDeselect={false}
                value={space}
                onChange={setSpace}
                data={spaces.map((w) => ({ value: w.id, label: label(w) }))}
              />
            )}
          </div>
          {make.isError && !errors.name && (
            <Alert color="red">{Object.values(errors)[0] ?? errorMessage(make.error, tc)}</Alert>
          )}
          <FormActions onCancel={onClose}>
            <SubmitButton disabled={!name.trim()} loading={make.isPending}>
              {t("new.make")}
            </SubmitButton>
          </FormActions>
        </form>
      </div>
    </FormModal>
  );
}

function Way({
  on,
  onPick,
  icon,
  color,
  children,
}: {
  on: boolean;
  onPick: () => void;
  icon: string | null;
  color: string;
  children: React.ReactNode;
}) {
  return (
    <UnstyledButton
      aria-pressed={on}
      className={`flex items-start gap-3 rounded-xl border p-3 text-sm ${on ? "border-accent bg-surface" : "border-line hover:bg-surface"}`}
      onClick={onPick}
    >
      <TableMark table={{ icon, color }} />
      <span className="flex min-w-0 flex-col gap-0.5">{children}</span>
    </UnstyledButton>
  );
}

/** The name of a table, what it is for, its symbol and its colour. */
export function TableForm({ table, onClose }: { table: DataTable; onClose: () => void }) {
  const t = useTranslations("tables");
  const ts = useTranslations("workspaces.symbols");
  const tc = useTranslations();
  const update = useUpdateTable(table.id);
  const notify = useNotify();
  const [name, setName] = useState(table.name);
  const [description, setDescription] = useState(table.description ?? "");
  const [icon, setIcon] = useState(table.icon ?? null);
  const [color, setColor] = useState(table.color);
  const errors = fieldErrors(update.error, tc);
  return (
    <FormModal opened onClose={onClose} title={t("edit")} size="md">
      <form
        className="flex flex-col gap-4"
        aria-label={t("edit")}
        onSubmit={(e) => {
          e.preventDefault();
          update.mutate(
            { name: name.trim(), description, icon: icon ?? "", color },
            {
              onError: notify.error,
              onSuccess: () => {
                notify.saved();
                onClose();
              },
            },
          );
        }}
      >
        <TextInput
          data-autofocus
          label={t("name")}
          required
          maxLength={120}
          value={name}
          error={errors.name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <Textarea
          label={t("about")}
          description={t("aboutHelp")}
          autosize
          minRows={2}
          maxRows={8}
          maxLength={4000}
          value={description}
          error={errors.description}
          onChange={(e) => setDescription(e.currentTarget.value)}
        />
        <fieldset className="m-0 border-0 p-0">
          <legend className="mb-2 p-0 text-sm font-medium">{t("icon")}</legend>
          <div
            role="radiogroup"
            aria-label={t("icon")}
            className="grid grid-cols-[repeat(auto-fill,minmax(40px,1fr))] gap-1.5"
          >
            {[null, ...Object.keys(SYMBOLS)].map((s) => (
              <Tile
                key={s ?? "table"}
                choice={s}
                selected={icon}
                onSelect={setIcon}
                label={s ? ts(s) : t("iconTable")}
              >
                <TableMark table={{ icon: s, color }} size={30} />
              </Tile>
            ))}
          </div>
        </fieldset>
        <ColorSelect value={color} onChange={setColor} />
        <FormActions onCancel={onClose}>
          <SubmitButton disabled={!name.trim()} loading={update.isPending}>
            {tc("common.save")}
          </SubmitButton>
        </FormActions>
      </form>
    </FormModal>
  );
}
