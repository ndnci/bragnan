"use client";

import { Button, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconUpload } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { useUpdateWorkspace } from "@/lib/api";
import { pictureProblem } from "@/lib/avatars";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { COLORS, SYMBOLS, colorOf, type WorkspaceLook } from "@/lib/workspaces";
import { GiveFile } from "../files/ChooseFile";
import { SubmitButton } from "../Explain";
import { FormActions } from "../FormModal";
import { WorkspaceIcon, useWorkspaceLabel } from "../WorkspaceIcon";
import { Tile } from "./AvatarSettings";
import { useNotify } from "./ui";

type Look = { kind: "symbol"; symbol: string | null } | { kind: "picture"; file?: File };

const sameLook = (a: Look, b: Look) =>
  a.kind === b.kind &&
  (a.kind !== "symbol" || b.kind !== "symbol" || a.symbol === b.symbol) &&
  (a.kind !== "picture" || b.kind !== "picture" || a.file === b.file);

/**
 * Renames a workspace and chooses its icon: its first letter or a symbol, in a colour, or a
 * picture. Opened by its owners and administrators only (the server checks again).
 */
export function WorkspaceForm({ workspace, onDone }: { workspace: WorkspaceLook; onDone: () => void }) {
  const t = useTranslations("workspaces");
  const tc = useTranslations();
  const notify = useNotify();
  const label = useWorkspaceLabel();
  const update = useUpdateWorkspace(workspace.id);
  const initialName = label(workspace);
  const initialLook: Look = workspace.icon.picture_url
    ? { kind: "picture" }
    : { kind: "symbol", symbol: workspace.icon.symbol ?? null };
  const initialColor = colorOf(workspace.icon);
  const [name, setName] = useState(initialName);
  const [look, setLook] = useState<Look>(initialLook);
  const [color, setColor] = useState<string>(initialColor);
  const [file, setFile] = useState<File | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const errs = fieldErrors(update.error, tc);

  const iconOf = (l: Look): WorkspaceLook["icon"] =>
    l.kind === "picture"
      ? { picture_url: l.file ? preview : workspace.icon.picture_url }
      : { symbol: l.symbol, color };
  const shown = { ...workspace, name: name.trim() || initialName, default_name: false };
  const photo: Look | null = file
    ? { kind: "picture", file }
    : workspace.icon.picture_url
      ? { kind: "picture" }
      : null;

  const renamed = name.trim() !== initialName;
  const restyled = !sameLook(look, initialLook) || (look.kind === "symbol" && color !== initialColor);
  const picked = (f: File | null) => {
    if (!f) return;
    const p = pictureProblem(f);
    if (p) {
      setProblem(p === "too_large" ? t("tooLarge") : tc("errors.fields.not_image"));
      return;
    }
    setProblem(null);
    const reader = new FileReader();
    reader.onload = () => {
      setPreview(typeof reader.result === "string" ? reader.result : null);
      setFile(f);
      setLook({ kind: "picture", file: f });
    };
    reader.readAsDataURL(f);
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    update.mutate(
      {
        name: renamed ? name.trim() : undefined,
        icon: restyled && look.kind === "symbol" ? { symbol: look.symbol, color } : undefined,
        picture: look.kind === "picture" ? look.file : undefined,
      },
      { onSuccess: () => (notify.saved(), onDone()) },
    );
  };

  return (
    <form className="flex flex-col gap-4" onSubmit={submit} aria-label={t("editWho", { name: initialName })}>
      <div className="flex items-center gap-4">
        <WorkspaceIcon workspace={{ ...shown, icon: iconOf(look) }} size={64} />
        <TextInput
          data-autofocus
          className="flex-1"
          label={t("name")}
          required
          maxLength={120}
          value={name}
          onChange={(e) => setName(e.currentTarget.value)}
          error={errs.name}
        />
      </div>
      <div className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-sm font-medium" id="workspace-icon-label">
            {t("icon")}
          </span>
          <GiveFile onChange={picked} accept="image/png,image/jpeg,image/webp">
            {(props) => (
              <Button
                {...props}
                size="compact-xs"
                variant="default"
                leftSection={<IconUpload size={14} aria-hidden="true" />}
              >
                {t("upload")}
              </Button>
            )}
          </GiveFile>
        </div>
        <div
          role="radiogroup"
          aria-labelledby="workspace-icon-label"
          className="grid grid-cols-[repeat(auto-fill,minmax(40px,1fr))] gap-1.5"
        >
          <Tile
            choice={{ kind: "symbol", symbol: null } as Look}
            selected={look}
            onSelect={setLook}
            equal={sameLook}
            label={t("letter")}
          >
            <WorkspaceIcon workspace={{ ...shown, icon: { color } }} size={30} />
          </Tile>
          {photo && (
            <Tile choice={photo} selected={look} onSelect={setLook} equal={sameLook} label={t("picture")}>
              <WorkspaceIcon workspace={{ ...shown, icon: iconOf(photo) }} size={30} />
            </Tile>
          )}
          {Object.keys(SYMBOLS).map((symbol) => (
            <Tile
              key={symbol}
              choice={{ kind: "symbol", symbol } as Look}
              selected={look}
              onSelect={setLook}
              equal={sameLook}
              label={t(`symbols.${symbol}`)}
            >
              <WorkspaceIcon workspace={{ ...shown, icon: { symbol, color } }} size={30} />
            </Tile>
          ))}
        </div>
        <p className="m-0 text-[11px] text-muted">{t("uploadHelp")}</p>
      </div>
      {look.kind === "symbol" && (
        <div className="flex flex-col gap-2">
          <span className="text-sm font-medium" id="workspace-color-label">
            {t("color")}
          </span>
          <div role="radiogroup" aria-labelledby="workspace-color-label" className="flex flex-wrap gap-1.5">
            {COLORS.map((c) => (
              <Tile key={c} choice={c} selected={color} onSelect={setColor} round label={t(`colors.${c}`)}>
                <span
                  className="block h-6 w-6 rounded-full"
                  style={{ background: `var(--mantine-color-${c}-filled)` }}
                />
              </Tile>
            ))}
          </div>
        </div>
      )}
      {(problem ?? errs.picture ?? errs.symbol ?? errs.color ?? (update.error && !errs.name)) && (
        <Alert color="red" variant="light">
          {problem ?? errs.picture ?? errs.symbol ?? errs.color ?? errorMessage(update.error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onDone}>
        <SubmitButton
          loading={update.isPending}
          disabled={!name.trim() || (!renamed && !restyled)}
          reason={!name.trim() ? undefined : tc("common.nothingChanged")}
        >
          {tc("common.save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
