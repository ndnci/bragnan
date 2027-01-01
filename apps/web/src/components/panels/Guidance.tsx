"use client";

import { isAsking } from "@bragnan/client/asking";
import { MOST_FILES, MOST_WORDS } from "@bragnan/client/guidance";
import { groupModels, modelKey, type ChoosableModel } from "@bragnan/client/modelChoice";
import type { Schemas } from "@bragnan/sdk";
import { Button, Loader, Textarea } from "@mantine/core";
import { IconFile, IconPencil } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import {
  useFiles,
  useGuidance,
  useModelChoice,
  useProviderName,
  useSetGuidance,
  useTools,
  type GuidancePlace,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useModelEnds } from "@/lib/modelEnds";
import { useToolOptions } from "@/lib/tools";
import { DisabledReason, Explained, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Notice } from "../Notice";
import { ProviderMark } from "../ProviderMark";
import { MultiSelect, Select } from "../Select";
import { useNotify } from "./ui";

type Guidance = Schemas["GuidanceView"];

/** What Bragnan follows in a topic or in a shared space (ADR-0257), in short, and the way to change it. */
export function GuidanceLine({ place, name }: { place: GuidancePlace; name: string }) {
  const t = useTranslations("guidance");
  const tips = useTranslations("tips");
  const tw = useTranslations("workspaces");
  const tc = useTranslations();
  const guidance = useGuidance(place);
  const [editing, setEditing] = useState(false);
  const g = guidance.data;
  if (!g) return guidance.isError ? <Notice>{errorMessage(guidance.error, tc)}</Notice> : null;
  const facts = [
    g.model && t("facts.model", { model: g.model }),
    g.files.length > 0 && t("facts.files", { count: g.files.length }),
    g.tools_off.length > 0 && t("facts.tools", { count: g.tools_off.length }),
  ].filter((f): f is string => !!f);
  const change = t(g.words || facts.length > 0 ? "edit" : "write");
  return (
    <div
      className="flex flex-wrap items-start gap-2 border-t border-line pt-2 text-sm"
      data-testid="guidance"
    >
      <div className="words">
        <span className="font-medium">{t("title")}</span>
        {facts.length > 0 && <span className="text-xs text-muted"> · {facts.join(" · ")}</span>}
        {g.words ? (
          <p className="m-0 line-clamp-3 whitespace-pre-line text-xs" dir="auto">
            {g.words}
          </p>
        ) : (
          facts.length === 0 && <p className="m-0 text-xs text-muted">{t(`none.${place.kind}`)}</p>
        )}
        {g.model_problem && <Notice tone="warn">{t("modelOff", { model: g.model ?? "" })}</Notice>}
      </div>
      <DisabledReason reason={g.can_change ? null : tw("onlyManagers")} info={tips(`guidance.${place.kind}`)}>
        <Button
          size="compact-xs"
          variant="subtle"
          color="gray"
          leftSection={<IconPencil size={14} aria-hidden="true" />}
          // Its words first, or who speaks to their computer could not press what they read.
          aria-label={`${change}: ${t("editWho", { name })}`}
          data-info={tips(`guidance.${place.kind}`)}
          disabled={!g.can_change}
          onClick={() => setEditing(true)}
        >
          {change}
        </Button>
      </DisabledReason>
      <GuidanceForm place={place} name={name} opened={editing} onClose={() => setEditing(false)} />
    </div>
  );
}

/** The window where it is written, opened from the topic, its space, or the label above the message box. */
export function GuidanceForm({
  place,
  name,
  opened,
  onClose,
}: {
  place: GuidancePlace;
  name: string;
  opened: boolean;
  onClose: () => void;
}) {
  const t = useTranslations("guidance");
  return (
    <FormModal opened={opened} onClose={onClose} title={t("editWho", { name })} size="lg">
      <Fill place={place} onDone={onClose} />
    </FormModal>
  );
}

function Fill({ place, onDone }: { place: GuidancePlace; onDone: () => void }) {
  const tc = useTranslations();
  const guidance = useGuidance(place);
  if (guidance.data) return <Fields place={place} saved={guidance.data} onDone={onDone} />;
  return guidance.isError ? <Notice>{errorMessage(guidance.error, tc)}</Notice> : <Loader size="sm" />;
}

function Fields({ place, saved, onDone }: { place: GuidancePlace; saved: Guidance; onDone: () => void }) {
  const t = useTranslations("guidance");
  const tc = useTranslations();
  const save = useSetGuidance(place);
  const notify = useNotify();
  const [words, setWords] = useState(saved.words);
  const [off, setOff] = useState(saved.tools_off);
  const [files, setFiles] = useState<Schemas["GuidanceFile"][]>(saved.files);
  const [model, setModel] = useState(
    saved.provider_id && saved.model
      ? modelKey({ provider_id: saved.provider_id, model: saved.model })
      : null,
  );
  const [errors, setErrors] = useState<Record<string, string>>({});
  const choice = useModelChoice(null, place.kind === "topic");
  const picked = choice.data?.models.find((m) => modelKey(m) === model);
  // One that can no longer be chosen stays until another takes its place, as its notice says.
  const kept = !picked && model !== null && saved.provider_id && saved.model;
  const tooLong = words.length > MOST_WORDS;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setErrors({});
    save.mutate(
      {
        words,
        tools_off: off,
        files: files.map((f) => f.id),
        provider_id: picked?.provider_id ?? (kept ? saved.provider_id : null),
        model: picked?.model ?? (kept ? saved.model : null),
      },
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
    <form className="flex flex-col gap-4" onSubmit={submit}>
      <Textarea
        label={t("words")}
        description={t(`wordsAbout.${place.kind}`)}
        placeholder={t(`example.${place.kind}`)}
        autosize
        minRows={4}
        maxRows={14}
        dir="auto"
        data-autofocus
        value={words}
        onChange={(e) => setWords(e.currentTarget.value)}
        error={tooLong ? t("tooLong", { count: words.length }) : errors.words}
      />
      {place.kind === "topic" && (
        <ModelField
          models={choice.data?.models ?? []}
          value={model}
          onChange={setModel}
          error={errors.model}
        />
      )}
      {saved.model_problem && model !== null && !picked && (
        <Notice tone="warn">{t("modelOff", { model: saved.model ?? "" })}</Notice>
      )}
      <FilesField
        workspace={place.kind === "space" ? place.id : undefined}
        value={files}
        onChange={setFiles}
        error={errors.files}
      />
      <ToolsField value={off} onChange={setOff} error={errors.tools_off} />
      <FormActions onCancel={onDone}>
        <SubmitButton
          loading={save.isPending}
          disabled={tooLong}
          reason={t("tooLong", { count: words.length })}
        >
          {t("save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function ModelField({
  models,
  value,
  onChange,
  error,
}: {
  models: readonly ChoosableModel[];
  value: string | null;
  onChange: (value: string | null) => void;
  error?: string;
}) {
  const t = useTranslations("guidance");
  const name = useProviderName();
  const ends = useModelEnds();
  return (
    <Select
      label={t("model")}
      description={t("modelAbout")}
      placeholder={t("modelUsual")}
      clearable
      value={value}
      onChange={onChange}
      error={error}
      nothingFoundMessage={t("modelNone")}
      data={groupModels(models, (m) => name({ label: m.provider_label, kind: m.provider_kind })).map((g) => ({
        group: g.label,
        items: g.models.map((m) => ({
          value: modelKey(m),
          label: m.model,
          icon: <ProviderMark kind={g.kind} size={16} />,
          hint: ends(m.ends)?.text,
        })),
      }))}
    />
  );
}

/** Files looked for by their name: those of the space for a space, all of the person's for a topic. */
function FilesField({
  workspace,
  value,
  onChange,
  error,
}: {
  workspace?: string;
  value: Schemas["GuidanceFile"][];
  onChange: (value: Schemas["GuidanceFile"][]) => void;
  error?: string;
}) {
  const t = useTranslations("guidance");
  const [search, setSearch] = useState("");
  const found = useFiles({ q: search.trim() || undefined, workspace_id: workspace });
  const listed = found.data?.files ?? [];
  const known = [...value, ...listed.filter((f) => !value.some((v) => v.id === f.id))];
  return (
    <MultiSelect
      label={t("files")}
      description={t(workspace ? "filesAboutSpace" : "filesAbout")}
      placeholder={t("filesPick")}
      maxValues={MOST_FILES}
      value={value.map((f) => f.id)}
      onChange={(ids) =>
        onChange(ids.flatMap((id) => known.filter((f) => f.id === id).map(({ id, name }) => ({ id, name }))))
      }
      searchValue={search}
      onSearchChange={setSearch}
      searching={isAsking(found)}
      // The server looked for the words already.
      filter={(option) => known.some((f) => f.id === option.value)}
      nothingFoundMessage={t("filesNone")}
      error={error}
      data={known.map((f) => ({
        value: f.id,
        label: f.name,
        icon: <IconFile size={16} aria-hidden="true" />,
      }))}
    />
  );
}

function ToolsField({
  value,
  onChange,
  error,
}: {
  value: string[];
  onChange: (value: string[]) => void;
  error?: string;
}) {
  const t = useTranslations("guidance");
  const tools = useTools().data?.tools ?? [];
  return (
    <MultiSelect
      label={t("tools")}
      description={t("toolsAbout")}
      placeholder={t("toolsPick")}
      value={value}
      onChange={onChange}
      error={error}
      data={useToolOptions(tools, value)}
    />
  );
}

/** On the label of the topic the next message goes on with: its instructions, one press away. */
export function GuidanceButton({ topic, title }: { topic: string; title: string }) {
  const t = useTranslations("guidance");
  const guidance = useGuidance({ kind: "topic", id: topic });
  const [open, setOpen] = useState(false);
  const written = !!guidance.data?.updated_at;
  return (
    <>
      <Explained info={t(written ? "chipOn" : "chipOff")}>
        <Button
          size="compact-xs"
          radius="xl"
          variant={written ? "light" : "subtle"}
          color={written ? "accent" : "gray"}
          // The title of the topic is cut first.
          className="shrink-0"
          data-testid="topic-guidance"
          onClick={() => setOpen(true)}
        >
          {t("title")}
        </Button>
      </Explained>
      <GuidanceForm
        place={{ kind: "topic", id: topic }}
        name={title}
        opened={open}
        onClose={() => setOpen(false)}
      />
    </>
  );
}
