"use client";

import { Accordion, Alert, Button, FileButton, Switch, TextInput, Textarea } from "@mantine/core";
import { IconArrowLeft, IconDownload, IconPlus, IconUpload } from "@tabler/icons-react";
import { useState } from "react";
import { useTranslations } from "next-intl";
import {
  useCreateSkill,
  useDeleteSkill,
  useImportSkill,
  useSetSkillStatus,
  useSkillFiles,
  useSkills,
  useUpdateSkill,
  type Skill,
} from "@/lib/api";
import { DisabledReason, InfoBadge } from "../../Explain";
import { Card, Empty, PanelSkeleton, useNotify } from "../ui";
import { usePanelPage } from "@/lib/scrollMemory";
import { useTools } from "@/lib/api";
import { useToolOptions } from "@/lib/tools";
import { usePanelRoute, useUi } from "@/lib/store";
import { MultiSelect } from "../../Select";

/**
 * Skills (PL-006): procedures the agent follows. They grant nothing; a skill folder's scripts run
 * only in the sandbox, each run approved (ADR-0053). Those the agent proposed or that came from a
 * file wait here for the person's review, which shows every file.
 */
export function SkillsView() {
  const t = useTranslations("skills");
  const notify = useNotify();
  const list = useSkills();
  const importFile = useImportSkill();
  const { skill } = usePanelRoute("skills");
  const go = useUi((s) => s.go);
  const [creating, setCreating] = useState(false);
  const open = creating ? "new" : skill;
  const setOpen = (id?: string) => {
    setCreating(false);
    go({ panel: "skills", skill: id });
  };

  usePanelPage(1, open ?? "list");

  if (!list.data) return <PanelSkeleton rows={3} />;
  const current = list.data.find((s) => s.id === open);
  if (open === "new" || current)
    return <SkillEditor key={current?.id ?? "new"} skill={current ?? null} onClose={() => setOpen()} />;

  const review = list.data.filter((s) => s.status === "review");
  const rest = list.data.filter((s) => s.status !== "review");
  return (
    <div className="flex flex-col gap-4">
      {review.length > 0 && (
        <Card id="skills-review" title={t("reviewTitle")} intro={t("reviewIntro")}>
          <SkillList skills={review} label={t("reviewTitle")} onOpen={setOpen} />
        </Card>
      )}
      <Card
        id="skills-list"
        title={t("title")}
        intro={t("intro")}
        actions={
          <>
            <FileButton
              accept=".md,.zip,text/markdown,text/plain,application/zip"
              onChange={(file) =>
                file &&
                importFile.mutate(file, {
                  onSuccess: (s) => {
                    notify.saved(t("imported", { name: s.name }));
                    setOpen(s.id);
                  },
                  onError: notify.error,
                })
              }
            >
              {(props) => (
                <Button
                  {...props}
                  variant="default"
                  size="compact-sm"
                  loading={importFile.isPending}
                  leftSection={<IconUpload size={14} aria-hidden="true" />}
                >
                  {t("import")}
                </Button>
              )}
            </FileButton>
            <Button
              size="compact-sm"
              leftSection={<IconPlus size={14} aria-hidden="true" />}
              onClick={() => setCreating(true)}
            >
              {t("new")}
            </Button>
          </>
        }
      >
        {rest.length === 0 ? (
          <Empty>{t("empty")}</Empty>
        ) : (
          <SkillList skills={rest} label={t("title")} onOpen={setOpen} />
        )}
      </Card>
    </div>
  );
}

function SkillList({
  skills,
  label,
  onOpen,
}: {
  skills: Skill[];
  label: string;
  onOpen: (id: string) => void;
}) {
  const t = useTranslations("skills");
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={label}>
      {skills.map((s) => (
        <li key={s.id}>
          <button
            type="button"
            onClick={() => onOpen(s.id)}
            className="flex w-full cursor-pointer items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2 text-start"
          >
            <span className="min-w-0 flex-1">
              <span className="block text-sm">{s.name}</span>
              <span className="block truncate text-xs text-muted">{s.description}</span>
            </span>
            <span className="flex flex-wrap items-center justify-end gap-1">
              {s.status === "review" && (
                <InfoBadge info={t("statusInfo.review")} size="xs" variant="light" color="yellow">
                  {t("status.review")}
                </InfoBadge>
              )}
              {s.status === "disabled" && (
                <InfoBadge info={t("statusInfo.disabled")} size="xs" variant="light" color="gray">
                  {t("status.disabled")}
                </InfoBadge>
              )}
              {s.source !== "user" && (
                <InfoBadge info={t(`sourceInfo.${s.source}`)} size="xs" variant="light" color="accent">
                  {t(`source.${s.source}`)}
                </InfoBadge>
              )}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

function SkillEditor({ skill, onClose }: { skill: Skill | null; onClose: () => void }) {
  const t = useTranslations("skills");
  const tc = useTranslations("common");
  const notify = useNotify();
  const create = useCreateSkill();
  const update = useUpdateSkill();
  const setStatus = useSetSkillStatus();
  const remove = useDeleteSkill();
  const [name, setName] = useState(skill?.name ?? "");
  const [description, setDescription] = useState(skill?.description ?? "");
  const [instructions, setInstructions] = useState(skill?.instructions ?? "");
  const [tools, setTools] = useState<string[]>(skill?.tools ?? []);
  const known = useTools();
  const toolOptions = useToolOptions(known.data?.tools ?? [], tools);
  const body = { name, description, instructions, tools };
  const origin = (skill?.origin ?? {}) as Record<string, string | undefined>;
  const skippedRaw = (skill?.origin as { skipped?: unknown } | undefined)?.skipped;
  const skipped = Array.isArray(skippedRaw) ? skippedRaw.map(String) : [];

  const save = () => {
    const done = { onSuccess: () => notify.saved(), onError: notify.error };
    if (skill) update.mutate({ id: skill.id, body }, done);
    else create.mutate(body, { onSuccess: () => onClose(), onError: notify.error });
  };

  return (
    <div className="flex flex-col gap-4">
      <div>
        <Button
          variant="subtle"
          size="compact-sm"
          leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
          onClick={onClose}
        >
          {t("back")}
        </Button>
      </div>
      {skill?.status === "review" && (
        <Alert color="yellow" variant="light" title={t("reviewAlertTitle")}>
          <div className="flex flex-col gap-2 text-sm">
            <span>{skill.source === "agent" ? t("reviewAlertAgent") : t("reviewAlertImport")}</span>
            <div className="flex flex-wrap gap-2">
              <Button
                size="compact-sm"
                loading={setStatus.isPending}
                onClick={() =>
                  setStatus.mutate(
                    { id: skill.id, status: "active" },
                    { onSuccess: () => notify.saved(t("approved")), onError: notify.error },
                  )
                }
              >
                {t("approve")}
              </Button>
              <Button
                size="compact-sm"
                variant="default"
                onClick={() => remove.mutate(skill.id, { onSuccess: onClose, onError: notify.error })}
              >
                {t("reject")}
              </Button>
            </div>
          </div>
        </Alert>
      )}
      {skill && skill.unknown_tools.length > 0 && (
        <Alert color="gray" variant="light">
          {t("unknownTools", { tools: skill.unknown_tools.join(", ") })}
        </Alert>
      )}
      <Card id="skill-edit" title={skill ? skill.name : t("newTitle")} intro={t("editorIntro")}>
        <TextInput
          label={t("fields.name")}
          description={t("fields.nameHint")}
          value={name}
          maxLength={64}
          onChange={(e) => setName(e.currentTarget.value.toLowerCase().replace(/[^a-z0-9-]/g, "-"))}
        />
        <TextInput
          label={t("fields.description")}
          description={t("fields.descriptionHint")}
          value={description}
          maxLength={500}
          onChange={(e) => setDescription(e.currentTarget.value)}
        />
        <MultiSelect
          label={t("fields.tools")}
          description={t("fields.toolsHint")}
          placeholder={t("fields.toolsPick")}
          data={toolOptions}
          value={tools}
          maxValues={20}
          onChange={setTools}
        />
        <Textarea
          label={t("fields.instructions")}
          description={t("fields.instructionsHint")}
          value={instructions}
          autosize
          minRows={6}
          maxRows={20}
          maxLength={20000}
          onChange={(e) => setInstructions(e.currentTarget.value)}
        />
        {skill && skill.status !== "review" && (
          <Switch
            color="accent"
            checked={skill.status === "active"}
            label={t("fields.active")}
            description={t("fields.activeHint")}
            onChange={(e) =>
              setStatus.mutate(
                { id: skill.id, status: e.currentTarget.checked ? "active" : "disabled" },
                { onError: notify.error },
              )
            }
          />
        )}
        <div className="flex flex-wrap items-center gap-2">
          <DisabledReason reason={!name || !description.trim() || !instructions.trim() ? t("needs") : null}>
            <Button
              loading={create.isPending || update.isPending}
              disabled={!name || !description.trim() || !instructions.trim()}
              onClick={save}
            >
              {skill ? tc("save") : t("create")}
            </Button>
          </DisabledReason>
          {skill && (
            <>
              <Button
                component="a"
                href={`/api/v1/skills/${skill.id}/export`}
                download
                variant="default"
                leftSection={<IconDownload size={14} aria-hidden="true" />}
              >
                {t("export")}
              </Button>
              <Button
                variant="light"
                color="red"
                onClick={() => remove.mutate(skill.id, { onSuccess: onClose, onError: notify.error })}
              >
                {t("delete")}
              </Button>
            </>
          )}
        </div>
      </Card>
      {skill && skill.files.length > 0 && <SkillFiles id={skill.id} />}
      {skill && (
        <Card id="skill-origin" title={t("originTitle")}>
          <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-xs">
            <dt className="text-muted">{t("originSource")}</dt>
            <dd className="m-0">{t(`source.${skill.source}`)}</dd>
            {(["file", "author", "license", "version", "url"] as const).map(
              (k) =>
                origin[k] && (
                  <div key={k} className="contents">
                    <dt className="text-muted">{t(`origin.${k}`)}</dt>
                    <dd className="m-0 break-all">{origin[k]}</dd>
                  </div>
                ),
            )}
            {skipped.length > 0 && (
              <>
                <dt className="text-muted">{t("origin.skipped")}</dt>
                <dd className="m-0 break-all">{skipped.join(", ")}</dd>
              </>
            )}
            {origin.sha256 && (
              <>
                <dt className="text-muted">SHA-256</dt>
                <dd className="m-0 font-mono">{origin.sha256.slice(0, 16)}…</dd>
              </>
            )}
            <dt className="text-muted">{t("originVersion")}</dt>
            <dd className="m-0">{skill.version}</dd>
          </dl>
        </Card>
      )}
    </div>
  );
}

/** A skill's references and scripts, in full, for the review (ADR-0053). */
function SkillFiles({ id }: { id: string }) {
  const t = useTranslations("skills");
  const files = useSkillFiles(id);
  return (
    <Card id="skill-files" title={t("filesTitle")} intro={t("filesIntro")}>
      {!files.data ? (
        <PanelSkeleton rows={2} />
      ) : (
        <Accordion variant="separated" multiple>
          {files.data.map((f) => (
            <Accordion.Item key={f.path} value={f.path}>
              <Accordion.Control>
                <span className="flex items-center gap-2">
                  <span className="font-mono text-sm">{f.path}</span>
                  <InfoBadge
                    info={t(`fileKindInfo.${f.kind === "script" ? "script" : "reference"}`)}
                    size="xs"
                    variant="light"
                    color={f.kind === "script" ? "yellow" : "gray"}
                  >
                    {t(`fileKind.${f.kind === "script" ? "script" : "reference"}`)}
                  </InfoBadge>
                </span>
              </Accordion.Control>
              <Accordion.Panel>
                <pre className="m-0 max-h-96 overflow-auto rounded-lg bg-surface p-3 text-xs whitespace-pre-wrap">
                  {f.content}
                </pre>
              </Accordion.Panel>
            </Accordion.Item>
          ))}
        </Accordion>
      )}
    </Card>
  );
}
