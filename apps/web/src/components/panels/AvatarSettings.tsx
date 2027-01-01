"use client";

import { Button } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconUpload } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useMemo, useState, type FormEvent, type ReactNode } from "react";
import { useMe, useSetAvatar, useSetMyPicture } from "@/lib/api";
import { DRAWN, isDrawn, pictureProblem } from "@/lib/avatars";
import { fieldErrors, errorMessage } from "@/lib/errors";
import { GiveFile } from "../files/ChooseFile";
import { Avatar, type AvatarLook } from "../Avatar";
import { SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { useNotify } from "./ui";

/** How the signed-in person appears: their avatar, and the button that changes it. */
export function AvatarSettings() {
  const t = useTranslations("avatar");
  const { data: me } = useMe();
  const [editing, setEditing] = useState(false);
  if (!me) return null;
  return (
    <div className="mb-3 flex items-center gap-3">
      <Avatar name={me.user.display_name} avatar={me.user.avatar} size={56} />
      <Button size="xs" variant="default" onClick={() => setEditing(true)}>
        {t("change")}
      </Button>
      <FormModal opened={editing} onClose={() => setEditing(false)} title={t("title")} size="md">
        <AvatarForm name={me.user.display_name} current={me.user.avatar} onDone={() => setEditing(false)} />
      </FormModal>
    </div>
  );
}

type Choice = { kind: "initials" } | { kind: "drawn"; id: string } | { kind: "picture"; file?: File };

const same = (a: Choice, b: Choice) =>
  a.kind === b.kind &&
  (a.kind !== "drawn" || b.kind !== "drawn" || a.id === b.id) &&
  (a.kind !== "picture" || b.kind !== "picture" || a.file === b.file);

function AvatarForm({ name, current, onDone }: { name: string; current: AvatarLook; onDone: () => void }) {
  const t = useTranslations("avatar");
  const tc = useTranslations();
  const notify = useNotify();
  const setAvatar = useSetAvatar();
  const setPicture = useSetMyPicture();
  const initial: Choice = useMemo(
    () =>
      current.picture_url
        ? { kind: "picture" }
        : isDrawn(current.drawn)
          ? { kind: "drawn", id: current.drawn }
          : { kind: "initials" },
    [current],
  );
  const [choice, setChoice] = useState<Choice>(initial);
  const [file, setFile] = useState<File | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const pending = setAvatar.isPending || setPicture.isPending;
  const error = setAvatar.error ?? setPicture.error;
  const serverProblem = fieldErrors(error, tc).picture ?? fieldErrors(error, tc).drawn;

  const look = (c: Choice): AvatarLook =>
    c.kind === "drawn"
      ? { drawn: c.id }
      : c.kind === "picture"
        ? { picture_url: c.file ? preview : current.picture_url }
        : {};
  const picked = (file: File | null) => {
    if (!file) return;
    const p = pictureProblem(file);
    if (p) {
      setProblem(p === "too_large" ? t("tooLarge") : tc("errors.fields.not_image"));
      return;
    }
    setProblem(null);
    // Shown before it is sent: read here, in the browser.
    const reader = new FileReader();
    reader.onload = () => {
      setPreview(typeof reader.result === "string" ? reader.result : null);
      setFile(file);
      setChoice({ kind: "picture", file });
    };
    reader.readAsDataURL(file);
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const done = { onSuccess: () => (notify.saved(), onDone()) };
    if (choice.kind === "picture" && choice.file) setPicture.mutate(choice.file, done);
    else if (choice.kind === "drawn") setAvatar.mutate(choice.id, done);
    else if (choice.kind === "initials") setAvatar.mutate(null, done);
  };
  const photo: Choice | null = file
    ? { kind: "picture", file }
    : current.picture_url
      ? { kind: "picture" }
      : null;

  return (
    <form className="flex flex-col gap-4" onSubmit={submit} aria-label={t("title")}>
      <div className="flex items-center gap-4">
        <Avatar name={name} avatar={look(choice)} size={96} label={t("preview")} />
        <div className="flex min-w-0 flex-col gap-2">
          <p className="m-0 text-sm text-muted">{t("intro")}</p>
          <GiveFile onChange={picked} accept="image/png,image/jpeg,image/webp">
            {(props) => (
              <Button
                {...props}
                size="xs"
                variant="default"
                className="self-start"
                leftSection={<IconUpload size={14} aria-hidden="true" />}
              >
                {t("upload")}
              </Button>
            )}
          </GiveFile>
          <p className="m-0 text-[11px] text-muted">{t("uploadHelp")}</p>
        </div>
      </div>
      <div
        role="radiogroup"
        aria-label={t("choices")}
        className="grid grid-cols-[repeat(auto-fill,minmax(52px,1fr))] gap-2"
      >
        <Tile
          choice={{ kind: "initials" }}
          selected={choice}
          onSelect={setChoice}
          equal={same}
          round
          label={t("initials")}
        >
          <Avatar name={name} size={44} />
        </Tile>
        {photo && (
          <Tile choice={photo} selected={choice} onSelect={setChoice} equal={same} round label={t("photo")}>
            <Avatar name={name} avatar={look(photo)} size={44} />
          </Tile>
        )}
        {DRAWN.map((id, i) => (
          <Tile
            key={id}
            choice={{ kind: "drawn", id }}
            selected={choice}
            onSelect={setChoice}
            equal={same}
            round
            label={t("drawn", { n: i + 1 })}
          >
            <Avatar name={name} avatar={{ drawn: id }} size={44} />
          </Tile>
        ))}
      </div>
      {(problem ?? serverProblem ?? (error && errorMessage(error, tc))) && (
        <Alert color="red" variant="light">
          {problem ?? serverProblem ?? errorMessage(error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onDone}>
        <SubmitButton loading={pending} disabled={same(choice, initial)} reason={tc("common.nothingChanged")}>
          {tc("common.save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** One choice of a radio group drawn as a picture. */
export function Tile<C>({
  choice,
  selected,
  onSelect,
  label,
  equal = (a, b) => JSON.stringify(a) === JSON.stringify(b),
  round = false,
  children,
}: {
  choice: C;
  selected: C;
  onSelect: (c: C) => void;
  label: string;
  equal?: (a: C, b: C) => boolean;
  /** A round ring, around round pictures. */
  round?: boolean;
  children: ReactNode;
}) {
  const on = equal(choice, selected);
  return (
    <button
      type="button"
      role="radio"
      aria-checked={on}
      aria-label={label}
      title={label}
      onClick={() => onSelect(choice)}
      className={`grid aspect-square cursor-pointer place-items-center border-2 ${round ? "rounded-full" : "rounded-xl"} bg-transparent p-0.5 transition-colors ${
        on ? "border-[var(--accent)]" : "border-transparent hover:border-line"
      }`}
    >
      {children}
    </button>
  );
}
