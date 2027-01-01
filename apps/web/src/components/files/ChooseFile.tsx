"use client";

import { Button, CloseButton, Input, InputBase, Menu, Tooltip } from "@mantine/core";
import {
  IconDeviceDesktop,
  IconFile,
  IconFolder,
  IconFolderOpen,
  IconFolders,
  IconPlus,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useRef, useState, type ReactElement, type ReactNode, type Ref } from "react";
import { accepts } from "@bragnan/client/accepts";
import { ApiError } from "@bragnan/sdk";
import { fileContentUrl, useFile, useFiles, useMe, type FileEntry } from "@/lib/api";
import { usePhone } from "@/lib/screen";
import { DisabledReason } from "../Explain";
import { Explorer, type Picking } from "../explorer/Explorer";
import type { Item } from "../explorer/logic";
import type { Place } from "../explorer/Side";
import { FormActions, FormModal } from "../FormModal";
import { FileIcon } from "../panels/files/Rows";
import { useNotify } from "../panels/ui";
import { Select } from "../Select";
import { useCurrentWorkspace, useWorkspaceLabel, WorkspaceIcon } from "../WorkspaceIcon";

interface Choosing extends Pick<Picking, "what" | "fits" | "accept" | "not" | "sends"> {
  /** The only space it may come from; any of the person's otherwise. */
  workspace?: string;
  /** Where it opens: beside what is chosen already. */
  from?: { workspace?: string; folder?: string };
  /** All of the files is an answer too, where a folder is chosen. */
  root?: boolean;
  /** What the button does, when it is more than to choose. */
  confirm?: string;
  /** What it will do with it, above the files. */
  note?: ReactNode;
  /** What the button does is under way. */
  busy?: boolean;
  /** Of several, no more than these. */
  most?: number;
  /** Said under the space, once it is another one than where it opened. */
  elsewhere?: string;
}

interface WindowProps extends Choosing {
  opened: boolean;
  onClose: () => void;
  title?: ReactNode;
  onFiles?: (files: FileEntry[]) => void;
  /** No folder is the root of the space. */
  onFolder?: (folder: string | undefined, workspace: string | undefined) => void;
}

/** The explorer of Files in a window, to choose what is in it: the same wherever something is chosen (ADR-0300). */
export function ChooseWindow({ opened, onClose, title, ...choosing }: WindowProps) {
  const t = useTranslations("files.choose");
  return (
    <FormModal
      opened={opened}
      onClose={onClose}
      title={title ?? t(`title.${choosing.what}`)}
      size={980}
      fullScreen={usePhone()}
    >
      {/* Inside the form that asked, as React sees it: the one that makes a folder must not send that one too. */}
      <div
        className="flex h-[min(70dvh,680px)] min-h-0 flex-col gap-3 overflow-y-auto max-sm:h-[calc(100dvh-5.5rem)]"
        onSubmit={(e) => e.stopPropagation()}
        data-testid="choose-file"
      >
        <Content {...choosing} onClose={onClose} />
      </div>
    </FormModal>
  );
}

function Content({
  workspace,
  from,
  root,
  confirm,
  elsewhere,
  note,
  busy,
  most,
  onFiles,
  onFolder,
  onClose,
  ...picking
}: Omit<WindowProps, "opened" | "title">) {
  const t = useTranslations("files.choose");
  const te = useTranslations("files.explorer");
  const label = useWorkspaceLabel();
  const { data: me } = useMe();
  const here = useCurrentWorkspace()?.id;
  const spaces = me?.workspaces ?? [];
  const start = workspace ?? from?.workspace ?? here;
  const [space, setSpace] = useState(start);
  const [place, setPlace] = useState<Place>({ view: "all", folder: from?.folder });
  const open = spaces.find((w) => w.id === space);
  const { what } = picking;

  const done = (items: Item[], folder?: { id?: string }) => {
    if (busy || (most !== undefined && items.length > most)) return;
    if (what === "folder") onFolder?.(items[0]?.id ?? folder?.id, space);
    else onFiles?.(items.flatMap((i) => (i.file ? [i.file] : [])));
  };
  return (
    <>
      {note && <p className="m-0 text-xs text-muted">{note}</p>}
      {!workspace && spaces.length > 1 && (
        <Select
          className="max-w-xs"
          size="xs"
          label={te("space")}
          description={space === start ? undefined : elsewhere}
          allowDeselect={false}
          value={space ?? null}
          onChange={(v) => {
            setSpace(v ?? undefined);
            setPlace({ view: "all" });
          }}
          data={spaces.map((w) => ({
            value: w.id,
            label: label(w),
            icon: <WorkspaceIcon workspace={w} size={16} />,
          }))}
        />
      )}
      <Explorer
        key={space}
        workspace={space}
        rootName={open && spaces.length > 1 ? label(open) : undefined}
        place={place}
        onPlace={setPlace}
        onFile={() => undefined}
        picking={{
          ...picking,
          onPick: (items) => done(items),
          foot: ({ picked, folder }) => {
            const [one] = picked;
            // The folder that is open is the choice, until one in it is selected.
            const into = what === "folder" && !one && (folder?.id || root) ? folder : undefined;
            const names = one ? picked.map((i) => i.name).join(", ") : into?.name;
            const why =
              names === undefined
                ? t(`first.${what}`)
                : most !== undefined && picked.length > most
                  ? t("full", { count: most })
                  : null;
            return (
              <div className="flex flex-wrap items-center justify-end gap-2">
                <p
                  className="m-0 flex min-w-0 flex-[1_1_12rem] items-center gap-1.5 text-sm"
                  aria-live="polite"
                >
                  {names !== undefined && what === "folder" && (
                    <IconFolder size={16} className="shrink-0 text-accent" aria-hidden="true" />
                  )}
                  <span className={`truncate ${names === undefined ? "text-muted" : "font-medium"}`}>
                    {names ?? t(`first.${what}`)}
                  </span>
                </p>
                <FormActions onCancel={onClose}>
                  <DisabledReason reason={why}>
                    <Button disabled={!!why} loading={busy} onClick={() => done(picked, into)}>
                      {confirm ?? t("do")}
                    </Button>
                  </DisabledReason>
                </FormActions>
              </div>
            );
          },
        }}
      />
    </>
  );
}

/** What a field of files has of any field. */
interface FieldProps {
  label?: ReactNode;
  "aria-label"?: string;
  description?: ReactNode;
  placeholder?: string;
  error?: ReactNode;
  required?: boolean;
  disabled?: boolean;
  className?: string;
  /** The first field of its window. */
  focused?: boolean;
  /** Its reason is on the screen already. */
  "data-reason-shown"?: boolean;
}

/** The field itself: what is chosen, and a press opens the window. */
function Field({
  icon,
  name,
  placeholder,
  required,
  focused,
  onOpen,
  onClear,
  ...field
}: FieldProps & { icon: ReactNode; name?: string; onOpen: () => void; onClear?: () => void }) {
  const t = useTranslations("files.choose");
  const tf = useTranslations("errors.fields");
  return (
    <InputBase
      {...field}
      component="button"
      type="button"
      pointer
      data-autofocus={focused || undefined}
      withAsterisk={required}
      aria-haspopup="dialog"
      // Its label is its name: what is chosen, and that it is required, are said after it.
      aria-description={[name ?? placeholder, required && tf("required")].filter(Boolean).join(", ")}
      leftSection={icon}
      leftSectionPointerEvents="none"
      rightSection={
        onClear ? (
          <Tooltip label={t("clear")}>
            <CloseButton size="sm" aria-label={t("clear")} onClick={onClear} />
          </Tooltip>
        ) : (
          <IconFolderOpen size={16} className="text-muted" aria-hidden="true" />
        )
      }
      rightSectionPointerEvents={onClear ? "all" : "none"}
      onClick={onOpen}
    >
      <span className="block truncate">{name ?? <span className="text-muted">{placeholder}</span>}</span>
    </InputBase>
  );
}

/** One of the files, chosen in the explorer. One of this computer is sent there first. */
export function ChooseFile({
  value,
  onChange,
  clearable,
  placeholder,
  workspace,
  fits,
  accept,
  ...field
}: FieldProps &
  Pick<Choosing, "workspace" | "accept"> & {
    value?: string | null;
    onChange: (file: string | null) => void;
    clearable?: boolean;
    /** By its kind and its name. */
    fits?: (mime: string, name: string) => boolean;
  }) {
  const t = useTranslations("files.choose");
  const tc = useTranslations("common");
  const [open, setOpen] = useState(false);
  const file = useFile(value ?? null);
  return (
    <>
      <Field
        {...field}
        placeholder={placeholder ?? t("title.file")}
        icon={file.data && value ? <FileIcon mime={file.data.mime} size={16} /> : <IconFile size={16} />}
        name={value ? (file.data?.name ?? (file.isError ? t("gone") : tc("loading"))) : undefined}
        onOpen={() => setOpen(true)}
        onClear={clearable && value && !field.disabled ? () => onChange(null) : undefined}
      />
      <ChooseWindow
        what="file"
        opened={open}
        onClose={() => setOpen(false)}
        workspace={workspace}
        accept={accept}
        fits={fits && ((f) => fits(f.mime, f.name))}
        from={file.data && { workspace: file.data.workspace_id, folder: file.data.folder_id ?? undefined }}
        onFiles={([one]) => {
          setOpen(false);
          if (one) onChange(one.id);
        }}
      />
    </>
  );
}

export interface NamedFile {
  id: string;
  name: string;
}

/** Several of the files: those chosen, each with what takes it away, and a button for more. */
export function ChooseFiles({
  value,
  onChange,
  most,
  workspace,
  label,
  description,
  error,
  required,
  disabled,
  className,
  ...named
}: FieldProps &
  Pick<Choosing, "workspace"> & {
    value: NamedFile[];
    onChange: (files: NamedFile[]) => void;
    most?: number;
  }) {
  const t = useTranslations("files.choose");
  const [open, setOpen] = useState(false);
  const full = most !== undefined && value.length >= most;
  return (
    <Input.Wrapper
      className={className}
      label={label}
      description={description}
      error={error}
      withAsterisk={required}
      labelElement="div"
    >
      <div
        role="group"
        aria-label={named["aria-label"] ?? (typeof label === "string" ? label : undefined)}
        className="mt-1 flex flex-col items-start gap-1.5"
      >
        {value.length > 0 && (
          <ul className="m-0 flex w-full list-none flex-col gap-1 p-0">
            {value.map((f) => (
              <li
                key={f.id}
                className="flex items-center gap-2 rounded-lg border border-line px-2 py-1 text-sm"
              >
                <IconFile size={15} className="shrink-0 text-muted" aria-hidden="true" />
                <span className="min-w-0 flex-1 truncate" dir="auto">
                  {f.name}
                </span>
                {!disabled && (
                  <Tooltip label={t("remove", { name: f.name })}>
                    <CloseButton
                      size="sm"
                      aria-label={t("remove", { name: f.name })}
                      onClick={() => onChange(value.filter((v) => v.id !== f.id))}
                    />
                  </Tooltip>
                )}
              </li>
            ))}
          </ul>
        )}
        <DisabledReason reason={full && !disabled ? t("full", { count: most }) : null}>
          <Button
            size="compact-sm"
            variant="default"
            disabled={disabled || full}
            data-reason-shown={named["data-reason-shown"]}
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => setOpen(true)}
          >
            {t("title.files")}
          </Button>
        </DisabledReason>
      </div>
      <ChooseWindow
        what="files"
        opened={open}
        onClose={() => setOpen(false)}
        workspace={workspace}
        most={most}
        onFiles={(files) => {
          setOpen(false);
          const more = files.filter((f) => !value.some((v) => v.id === f.id));
          onChange([...value, ...more.map(({ id, name }) => ({ id, name }))].slice(0, most));
        }}
      />
    </Input.Wrapper>
  );
}

/**
 * A folder of the files. `root`: no folder is an answer too, all of the files, and this is its name. `usual`: the one it is when none is
 * chosen, which a press brings back.
 */
export function ChooseFolder({
  value,
  onChange,
  root,
  usual,
  placeholder,
  workspace,
  ...field
}: FieldProps &
  Pick<Choosing, "workspace"> & {
    value?: string | null;
    onChange: (folder: string | null) => void;
    root?: string;
    usual?: string;
  }) {
  const t = useTranslations("files.choose");
  const [open, setOpen] = useState(false);
  const chosen = useChosenFolder(value ?? undefined);
  return (
    <>
      <Field
        {...field}
        placeholder={placeholder ?? t("title.folder")}
        icon={!value && root ? <IconFolders size={16} /> : <IconFolder size={16} />}
        name={chosen?.name ?? root ?? usual}
        onOpen={() => setOpen(true)}
        onClear={usual && value ? () => onChange(null) : undefined}
      />
      <ChooseWindow
        what="folder"
        opened={open}
        onClose={() => setOpen(false)}
        root={root !== undefined}
        workspace={workspace}
        from={chosen?.from}
        onFolder={(id) => {
          setOpen(false);
          onChange(id ?? null);
        }}
      />
    </>
  );
}

/** The folder that is chosen: its way, as in the path of the explorer, and its space. */
function useChosenFolder(id: string | undefined) {
  const t = useTranslations("files.choose");
  const tc = useTranslations("common");
  const { data, isError } = useFiles(id ? { folder_id: id } : {});
  if (!id) return null;
  if (isError || data?.folder?.deleted_at) return { name: t("gone") };
  if (!data?.folder) return { name: tc("loading") };
  return {
    name: [...data.path, data.folder].map((f) => f.name).join(" / "),
    from: { workspace: data.workspace_id, folder: id },
  };
}

/** What the button of `GiveFile` takes: that of Mantine's `FileButton`, and what a menu adds. */
type GiveButton = { onClick: () => void; ref?: Ref<HTMLButtonElement> };

/**
 * A file to read, which need not be kept: one of this computer, sent as it is, or one that is in Files already. It takes the place of
 * Mantine's `FileButton`, with the same button inside.
 */
export function GiveFile<Multiple extends boolean = false>({
  accept,
  multiple,
  onChange,
  children,
}: {
  accept?: string;
  multiple?: Multiple;
  onChange: (given: Multiple extends true ? File[] : File | null) => void;
  children: (props: GiveButton) => ReactNode;
}) {
  const t = useTranslations("files.choose");
  const notify = useNotify();
  const input = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const give = (files: File[]) => {
    if (files.length === 0) return;
    onChange((multiple ? files : files[0]) as Multiple extends true ? File[] : File | null);
  };
  const read = async (chosen: FileEntry[]) => {
    setOpen(false);
    try {
      give(await Promise.all(chosen.map(contentOf)));
    } catch (e) {
      notify.error(e);
    }
  };
  return (
    <>
      <input
        ref={input}
        type="file"
        className="hidden"
        accept={accept}
        multiple={multiple}
        onChange={(e) => {
          const files = [...(e.currentTarget.files ?? [])];
          // The same one can be given again, once it was changed.
          e.currentTarget.value = "";
          give(files);
        }}
      />
      <Menu position="bottom-start">
        <Menu.Target>
          <Given>{children}</Given>
        </Menu.Target>
        <Menu.Dropdown>
          <Menu.Item
            leftSection={<IconDeviceDesktop size={16} aria-hidden="true" />}
            onClick={() => input.current?.click()}
          >
            {t("computer")}
          </Menu.Item>
          <Menu.Item
            leftSection={<IconFolderOpen size={16} aria-hidden="true" />}
            onClick={() => setOpen(true)}
          >
            {t("yours")}
          </Menu.Item>
        </Menu.Dropdown>
      </Menu>
      <ChooseWindow
        what={multiple ? "files" : "file"}
        // One of this computer has its own way, which keeps nothing.
        sends={false}
        opened={open}
        onClose={() => setOpen(false)}
        fits={(f) => accepts(accept, f.mime, f.name)}
        onFiles={(files) => void read(files)}
      />
    </>
  );
}

/** What the menu gives its target goes to the button itself, whatever is around it. */
function Given({ children, ...target }: { children: (props: GiveButton) => ReactNode }) {
  return children(target as GiveButton) as ReactElement;
}

async function contentOf(file: FileEntry): Promise<File> {
  const res = await fetch(fileContentUrl(file.id), { credentials: "include" });
  if (!res.ok) throw new ApiError(res.status, undefined);
  return new File([await res.blob()], file.name, { type: file.mime });
}
