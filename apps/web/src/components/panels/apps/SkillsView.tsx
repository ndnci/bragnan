"use client";

import {
  Accordion,
  Alert,
  Button,
  FileButton,
  SegmentedControl,
  Switch,
  TextInput,
  Textarea,
} from "@mantine/core";
import { IconArrowLeft, IconDownload, IconPlus, IconSearch, IconUpload } from "@tabler/icons-react";
import { useState, type ReactNode } from "react";
import { useTranslations } from "next-intl";
import {
  useCreateSkill,
  useDeleteSkill,
  useImportSkill,
  useMissingSkills,
  useRestoreSkill,
  useSetSkillStatus,
  useSkillFiles,
  useSkillPublications,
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
import { confirmAction } from "@/lib/confirm";
import { categoryOf, matches, useSkillText } from "@/lib/skills";
import { MultiSelect } from "../../Select";
import { LicenseBadge } from "../../LicenseSelect";
import { PublicationBadge, PublishSkill } from "./PublishSkill";
import { SkillCatalog } from "./SkillCatalog";

/**
 * Skills (PL-006): procedures the agent follows. They grant nothing; a skill folder's scripts run
 * only in the sandbox, each run approved (ADR-0053). Those the agent proposed or that came from a
 * file wait here for the person's review, which shows every file. Those that come with Bragnan are
 * ready to use, and the catalog has the ones other people published (ADR-0088).
 */
export function SkillsView() {
  const t = useTranslations("skills.views");
  const { skill, view } = usePanelRoute("skills");
  const go = useUi((s) => s.go);
  const views = (
    <SegmentedControl
      data-views
      className="self-start"
      aria-label={t("label")}
      value={view ?? "mine"}
      onChange={(v) => go({ panel: "skills", view: v === "catalog" ? "catalog" : undefined })}
      data={[
        { value: "mine", label: t("mine") },
        { value: "catalog", label: t("catalog") },
      ]}
    />
  );
  usePanelPage(1, view ?? skill ?? "list");
  if (view === "catalog")
    return (
      <div className="flex flex-col gap-4">
        {views}
        <SkillCatalog />
      </div>
    );
  return <MySkills views={views} />;
}

function MySkills({ views }: { views: ReactNode }) {
  const t = useTranslations("skills");
  const notify = useNotify();
  const list = useSkills();
  const importFile = useImportSkill();
  const { skill } = usePanelRoute("skills");
  const go = useUi((s) => s.go);
  const text = useSkillText();
  const [creating, setCreating] = useState(false);
  const [query, setQuery] = useState("");
  const open = creating ? "new" : skill;
  const setOpen = (id?: string) => {
    setCreating(false);
    go({ panel: "skills", skill: id });
  };

  if (!list.data) return <PanelSkeleton rows={3} />;
  const current = list.data.find((s) => s.id === open);
  if (open === "new" || current)
    return (
      <SkillEditor
        // A new revision, such as the original put back, starts from its own words.
        key={current ? `${current.id}/${current.version}` : "new"}
        skill={current ?? null}
        onClose={() => setOpen()}
      />
    );

  const q = query.trim();
  const found = list.data.filter((s) => {
    const { title, description } = text(s);
    return matches(q, title, description, s.name);
  });
  const review = found.filter((s) => s.status === "review");
  const rest = found.filter((s) => s.status !== "review" && s.source !== "bragnan");
  const shipped = found.filter((s) => s.status !== "review" && s.source === "bragnan");
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-2">
        {views}
        <TextInput
          className="min-w-0 flex-[1_1_220px]"
          aria-label={t("search")}
          placeholder={t("search")}
          leftSection={<IconSearch size={16} aria-hidden="true" />}
          value={query}
          onChange={(e) => setQuery(e.currentTarget.value)}
        />
      </div>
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
          <Empty>{q ? t("noMatch") : t("empty")}</Empty>
        ) : (
          <SkillList skills={rest} label={t("title")} onOpen={setOpen} />
        )}
      </Card>
      <ShippedSkills skills={shipped} searching={q !== ""} onOpen={setOpen} />
      <RemovedSkills query={q} />
    </div>
  );
}

/** The skills that come with Bragnan, by category (ADR-0088). */
function ShippedSkills({
  skills,
  searching,
  onOpen,
}: {
  skills: Skill[];
  searching: boolean;
  onOpen: (id: string) => void;
}) {
  const t = useTranslations("skills");
  const tc = useTranslations("apps.categories");
  const text = useSkillText();
  const groups = [...new Set(skills.map((s) => categoryOf(s) ?? "utilities"))]
    .map((id) => ({
      id,
      label: tc(id as Parameters<typeof tc>[0]),
      skills: skills
        .filter((s) => (categoryOf(s) ?? "utilities") === id)
        .sort((a, b) => text(a).title.localeCompare(text(b).title)),
    }))
    .sort((a, b) => a.label.localeCompare(b.label));
  return (
    <Card id="skills-shipped" title={t("shippedTitle")} intro={t("shippedIntro")}>
      {groups.length === 0 ? (
        <Empty>{searching ? t("noMatch") : t("shippedEmpty")}</Empty>
      ) : (
        groups.map((g) => (
          <div key={g.id} className="flex flex-col gap-2">
            <h4 className="m-0 text-xs font-semibold text-muted">{g.label}</h4>
            <SkillList skills={g.skills} label={g.label} onOpen={onOpen} />
          </div>
        ))
      )}
    </Card>
  );
}

/** The ones the person deleted: they stay away until asked back, and the search finds them too. */
function RemovedSkills({ query }: { query: string }) {
  const t = useTranslations("skills");
  const text = useSkillText();
  const notify = useNotify();
  const missing = useMissingSkills();
  const restore = useRestoreSkill();
  const removed = (missing.data ?? [])
    .map((s) => ({
      name: s.name,
      ...text({ ...s, shipped: { name: s.name, edited: false, update: false, retired: false } }),
    }))
    .filter((s) => matches(query, s.title, s.description, s.name));
  if (!removed.length) return null;
  return (
    <Card id="skills-removed" title={t("removedTitle")} intro={t("removedIntro")}>
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("removedTitle")}>
        {removed.map(({ name, title, description }) => (
          <li
            key={name}
            className="flex items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
          >
            <span className="min-w-0 flex-1">
              <span className="block text-sm">{title}</span>
              <span className="block truncate text-xs text-muted">{description}</span>
            </span>
            <Button
              size="compact-sm"
              variant="default"
              aria-label={`${t("putBack")} · ${title}`}
              loading={restore.isPending && restore.variables === name}
              onClick={() =>
                restore.mutate(name, {
                  onSuccess: () => notify.saved(t("isBack", { name: title })),
                  onError: notify.error,
                })
              }
            >
              {t("putBack")}
            </Button>
          </li>
        ))}
      </ul>
    </Card>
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
  const text = useSkillText();
  const sent = useSkillPublications();
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={label}>
      {skills.map((s) => {
        const { title, description } = text(s);
        const publication = sent.data?.items.find((p) => p.skill_id === s.id);
        return (
          <li key={s.id}>
            <button
              type="button"
              onClick={() => onOpen(s.id)}
              className="flex w-full cursor-pointer items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2 text-start"
            >
              <span className="min-w-0 flex-1">
                <span className="block text-sm">{title}</span>
                <span className="block truncate text-xs text-muted">{description}</span>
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
                <ShippedBadges skill={s} />
                {publication && <PublicationBadge publication={publication} />}
                {s.source !== "user" && s.source !== "bragnan" && (
                  <InfoBadge info={t(`sourceInfo.${s.source}`)} size="xs" variant="light" color="accent">
                    {t(`source.${s.source}`)}
                  </InfoBadge>
                )}
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** Where a skill that came with Bragnan stands, once it is no longer simply kept up to date. */
function ShippedBadges({ skill }: { skill: Skill }) {
  const t = useTranslations("skills.shippedState");
  const s = skill.shipped;
  if (!s) return null;
  const state = s.retired ? "retired" : s.update ? "update" : s.edited ? "edited" : null;
  if (!state) return null;
  return (
    <InfoBadge
      info={t(`${state}Info`)}
      size="xs"
      variant="light"
      color={state === "update" ? "accent" : "gray"}
    >
      {t(state)}
    </InfoBadge>
  );
}

/** A skill that came with Bragnan: how updates treat it, and the way back to the original. */
function ShippedNotice({ skill }: { skill: Skill }) {
  const t = useTranslations("skills.shippedState");
  const notify = useNotify();
  const restore = useRestoreSkill();
  const s = skill.shipped;
  if (!s) return null;
  const back = async () => {
    if (!(await confirmAction({ message: t("confirm"), confirmLabel: t(s.update ? "useNew" : "original") })))
      return;
    restore.mutate(s.name, { onSuccess: () => notify.saved(), onError: notify.error });
  };
  return (
    <Alert color={s.update ? "accent" : "gray"} variant="light">
      <div className="flex flex-col items-start gap-2 text-sm">
        <span>
          {t(s.retired ? "retiredBody" : s.update ? "updateBody" : s.edited ? "editedBody" : "intactBody")}
        </span>
        {s.edited && !s.retired && (
          <Button size="compact-sm" variant="default" loading={restore.isPending} onClick={back}>
            {t(s.update ? "useNew" : "original")}
          </Button>
        )}
      </div>
    </Alert>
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
  const text = useSkillText();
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
            <span>
              {t(
                skill.source === "agent"
                  ? "reviewAlertAgent"
                  : skill.source === "catalog"
                    ? "reviewAlertCatalog"
                    : "reviewAlertImport",
              )}
            </span>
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
      {skill?.shipped && <ShippedNotice skill={skill} />}
      <Card id="skill-edit" title={skill ? text(skill).title : t("newTitle")} intro={t("editorIntro")}>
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
      {skill && skill.source !== "bragnan" && skill.source !== "catalog" && <PublishSkill skill={skill} />}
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
                    <dd className="m-0 break-all">
                      {k === "license" ? <LicenseBadge id={origin[k]} /> : origin[k]}
                    </dd>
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
