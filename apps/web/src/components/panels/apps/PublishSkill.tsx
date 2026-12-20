"use client";

import { Button, Checkbox, Textarea, TextInput } from "@mantine/core";
import { IconUpload } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { useMe, usePublishSkill, useSkillPublications, type Skill, type SkillPublication } from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { categoryOf, titleOf } from "@/lib/skills";
import { DisabledReason, InfoBadge } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { MultiSelect, Select } from "../../Select";
import { Card, useNotify } from "../ui";

/** The categories of the catalog (`bragnan_apps::manifest::CATEGORIES`), in their order. */
const CATEGORIES = [
  "productivity",
  "communication",
  "writing",
  "finance",
  "shopping",
  "health",
  "home",
  "travel",
  "learning",
  "media",
  "developer",
  "data",
  "utilities",
] as const;

/** What most people share a text under; what each allows is said in the list. */
const LICENSES = { "CC-BY-4.0": "by", "CC0-1.0": "zero", MIT: "mit", "Apache-2.0": "apache" } as const;

const COLORS = { pending: "yellow", accepted: "green", refused: "red" } as const;

function stateOf(p: SkillPublication) {
  return p.status === "accepted" || p.status === "refused" ? p.status : "pending";
}

/** Where the last version the person sent stands. */
export function PublicationBadge({ publication }: { publication: SkillPublication }) {
  const t = useTranslations("skills.publish");
  const state = stateOf(publication);
  return (
    <InfoBadge info={t(`stateInfo.${state}`)} size="xs" variant="light" color={COLORS[state]}>
      {t(`state.${state}`)}
    </InfoBadge>
  );
}

/** Sharing one's own skill with everyone (ADR-0088): what it does, and the versions already sent. */
export function PublishSkill({ skill }: { skill: Skill }) {
  const t = useTranslations("skills.publish");
  const format = useFormatter();
  const sent = useSkillPublications();
  const [open, setOpen] = useState(false);
  if (!sent.data) return null;
  const mine = sent.data.items.filter((p) => p.skill_id === skill.id);
  const waiting = mine.some((p) => stateOf(p) === "pending");
  const reason = !sent.data.catalog
    ? t("noCatalog")
    : !sent.data.may_publish
      ? t("notAllowed")
      : skill.status === "review"
        ? t("reviewFirst")
        : waiting
          ? t("waiting")
          : null;
  return (
    <Card
      id="skill-publish"
      title={t("title")}
      intro={t("intro")}
      actions={
        <DisabledReason reason={reason}>
          <Button
            variant="default"
            size="compact-sm"
            disabled={reason !== null}
            leftSection={<IconUpload size={14} aria-hidden="true" />}
            onClick={() => setOpen(true)}
          >
            {t("button")}
          </Button>
        </DisabledReason>
      }
    >
      {mine.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("sentLabel")}>
          {mine.map((p) => (
            <li key={p.id} className="rounded-xl border border-line bg-surface px-3 py-2">
              <span className="flex flex-wrap items-center gap-2 text-sm">
                <span className="font-semibold">{p.version}</span>
                <span className="text-xs text-muted">
                  {format.dateTime(new Date(p.created_at), { dateStyle: "medium" })}
                </span>
                <PublicationBadge publication={p} />
              </span>
              {p.reason && <p className="m-0 mt-1 text-sm">{p.reason}</p>}
            </li>
          ))}
        </ul>
      )}
      {open && (
        <PublishForm
          skill={skill}
          version={sent.data.next_versions[skill.id] ?? "1.0.0"}
          onClose={() => setOpen(false)}
        />
      )}
    </Card>
  );
}

function PublishForm({ skill, version, onClose }: { skill: Skill; version: string; onClose: () => void }) {
  const t = useTranslations("skills.publish");
  const ta = useTranslations("apps");
  const tc = useTranslations();
  const notify = useNotify();
  const me = useMe();
  const publish = usePublishSkill();
  const category = categoryOf(skill);
  const [form, setForm] = useState({
    title: titleOf(skill.name),
    version,
    categories: category ? [category] : [],
    license: "CC-BY-4.0",
    author: me.data?.user.display_name ?? "",
    notes: "",
  });
  const [read, setRead] = useState(false);
  const errs = fieldErrors(publish.error, tc);
  const set = <K extends keyof typeof form>(k: K, v: (typeof form)[K]) => setForm((f) => ({ ...f, [k]: v }));
  const missing =
    !form.title.trim() || !form.author.trim() || !form.version.trim() || form.categories.length === 0;
  const reason = missing ? t("needsFields") : !read ? t("needsRead") : null;
  return (
    <FormModal opened onClose={onClose} title={t("formTitle", { name: skill.name })}>
      <form
        className="flex flex-col gap-4"
        onSubmit={(e) => {
          e.preventDefault();
          publish.mutate(
            { id: skill.id, body: { ...form, confirm: true } },
            {
              onSuccess: () => {
                notify.saved(t("sent", { name: form.title.trim() }));
                onClose();
              },
              onError: notify.error,
            },
          );
        }}
      >
        <p className="m-0 text-sm">{t("formIntro")}</p>
        <TextInput
          data-autofocus
          label={t("fields.title")}
          description={t("fields.titleHint")}
          value={form.title}
          maxLength={60}
          error={errs.title}
          onChange={(e) => set("title", e.currentTarget.value)}
        />
        <MultiSelect
          label={t("fields.categories")}
          description={t("fields.categoriesHint")}
          placeholder={t("fields.categoriesPick")}
          data={CATEGORIES.map((c) => ({ value: c, label: ta(`categories.${c}`) }))}
          value={form.categories}
          maxValues={3}
          error={errs.category}
          onChange={(v) => set("categories", v)}
        />
        {/* The two fields share their rows, so that a hint on two lines keeps the boxes level. */}
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 sm:gap-y-0">
          <TextInput
            className="sm:row-span-4 sm:grid sm:grid-rows-subgrid"
            label={t("fields.author")}
            description={t("fields.authorHint")}
            value={form.author}
            maxLength={100}
            error={errs.author}
            onChange={(e) => set("author", e.currentTarget.value)}
          />
          <TextInput
            className="sm:row-span-4 sm:grid sm:grid-rows-subgrid"
            label={t("fields.version")}
            description={t("fields.versionHint")}
            value={form.version}
            maxLength={40}
            error={errs.version}
            onChange={(e) => set("version", e.currentTarget.value)}
          />
        </div>
        <Select
          label={t("fields.license")}
          description={t("fields.licenseHint")}
          allowDeselect={false}
          value={form.license}
          onChange={(v) => v && set("license", v)}
          data={Object.entries(LICENSES).map(([l, key]) => ({
            value: l,
            label: l,
            hint: t(`licenses.${key}`),
          }))}
        />
        <Textarea
          label={t("fields.notes")}
          description={t("fields.notesHint")}
          value={form.notes}
          maxLength={4000}
          autosize
          minRows={2}
          onChange={(e) => set("notes", e.currentTarget.value)}
        />
        <Checkbox checked={read} onChange={(e) => setRead(e.currentTarget.checked)} label={t("read")} />
        <FormActions onCancel={onClose}>
          <DisabledReason reason={reason}>
            <Button type="submit" disabled={reason !== null} loading={publish.isPending}>
              {t("send")}
            </Button>
          </DisabledReason>
        </FormActions>
      </form>
    </FormModal>
  );
}
