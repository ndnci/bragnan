"use client";

import type { Schemas } from "@bragnan/sdk";
import { ActionIcon, Button, NumberInput, Switch, Textarea, TextInput, Tooltip } from "@mantine/core";
import { IconCake, IconPencil, IconPlus } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useBirthdays,
  useCreatePerson,
  useMergePerson,
  usePeople,
  usePeopleDuplicates,
  useUpdatePerson,
  type PersonInput,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { relationshipLabel } from "@/lib/relationship";
import { useUi, usePanelRoute } from "@/lib/store";
import { DisabledReason, InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, useNotify, ListSkeleton } from "../ui";
import { RelationshipField } from "./RelationshipField";

type Person = Schemas["Person"];

/** People the user knows: cards, birthdays and duplicates (M-006). */
export function People() {
  const t = useTranslations("memory");
  const [q, setQ] = useState("");
  const people = usePeople(q.trim());
  const [creating, setCreating] = useState(false);
  const { id } = usePanelRoute("memory");
  const go = useUi((s) => s.go);
  // Looked up among everyone, whatever is searched: a notification opens a person directly.
  const everyone = usePeople("");
  const focused = id ? everyone.data?.find((p) => p.entity_id === id) : undefined;
  const current = creating ? "new" : (focused ?? null);
  const done = () => {
    setCreating(false);
    if (id) go({ panel: "memory", tab: "people" });
  };

  return (
    <div className="flex flex-col gap-4">
      <Birthdays />
      <Duplicates />
      <Card
        id="people-title"
        title={t("people.title")}
        intro={t("people.intro")}
        actions={
          <Button
            size="xs"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => setCreating(true)}
          >
            {t("people.add")}
          </Button>
        }
      >
        <TextInput
          size="xs"
          label={t("people.search")}
          value={q}
          onChange={(e) => setQ(e.currentTarget.value)}
        />
        {!people.data ? (
          <ListSkeleton />
        ) : people.data.length === 0 ? (
          <Empty>{t("people.none")}</Empty>
        ) : (
          <ul className="m-0 grid list-none grid-cols-1 gap-2 p-0 sm:grid-cols-2">
            {people.data.map((p) => (
              <PersonCard
                key={p.entity_id}
                person={p}
                onEdit={() => go({ panel: "memory", tab: "people", id: p.entity_id })}
              />
            ))}
          </ul>
        )}
      </Card>
      {current && (
        <FormModal
          key={current === "new" ? "new" : current.entity_id}
          opened
          onClose={done}
          title={current === "new" ? t("people.add") : current.name}
        >
          <PersonForm person={current === "new" ? null : current} onDone={done} />
        </FormModal>
      )}
    </div>
  );
}

function birthdayLabel(p: Person, format: ReturnType<typeof useFormatter>) {
  if (!p.birth_day || !p.birth_month) return null;
  const d = new Date(Date.UTC(p.birth_year ?? 2000, p.birth_month - 1, p.birth_day));
  return p.birth_year
    ? format.dateTime(d, { dateStyle: "long", timeZone: "UTC" })
    : format.dateTime(d, { day: "numeric", month: "long", timeZone: "UTC" });
}

function PersonCard({ person: p, onEdit }: { person: Person; onEdit: () => void }) {
  const t = useTranslations("memory");
  const tr = useTranslations("memory.people.relationships");
  const format = useFormatter();
  const birthday = birthdayLabel(p, format);
  // The names of a card come from its title: what the assistant learned is the rest
  const learned = Object.entries((p.field_status as Record<string, string>) ?? {}).some(
    ([field, by]) => by === "inferred" && field !== "first_name" && field !== "last_name",
  );
  return (
    <li className="flex items-start gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="min-w-0 flex-1">
        <p className="m-0 flex flex-wrap items-center gap-x-2 text-sm font-medium">
          <span>
            {p.name}
            {p.nickname && <span className="text-muted"> · {p.nickname}</span>}
          </span>
          {p.is_self && (
            <InfoBadge info={t("people.selfInfo")} size="xs" variant="light" color="accent">
              {t("people.self")}
            </InfoBadge>
          )}
        </p>
        <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-muted">
          {p.relationship && <span>{relationshipLabel(p.relationship, tr)}</span>}
          {birthday && (
            <span className="inline-flex items-center gap-1">
              <IconCake size={12} aria-hidden="true" />
              {birthday}
              {p.age !== null && p.age !== undefined && ` · ${t("people.age", { age: p.age })}`}
            </span>
          )}
          {p.mentions > 1 && <span>{t("people.mentions", { count: p.mentions - 1 })}</span>}
          {learned && (
            <InfoBadge info={t("people.fromAgentInfo")} size="xs" variant="light" color="gray">
              {t("people.fromAgent")}
            </InfoBadge>
          )}
        </div>
        {p.notes && <p className="m-0 mt-1 text-xs">{p.notes}</p>}
      </div>
      {p.owned && (
        <Tooltip label={t("actions.edit")}>
          <ActionIcon variant="subtle" color="gray" aria-label={t("actions.edit")} onClick={onEdit}>
            <IconPencil size={16} />
          </ActionIcon>
        </Tooltip>
      )}
    </li>
  );
}

function PersonForm({ person, onDone }: { person: Person | null; onDone: () => void }) {
  const t = useTranslations("memory");
  const create = useCreatePerson();
  const update = useUpdatePerson();
  const notify = useNotify();
  const mutation = person ? update : create;
  const errs = fieldErrors(mutation.error, useTranslations());
  const [name, setName] = useState(person?.name ?? "");
  const [relationship, setRelationship] = useState(person?.relationship ?? "");
  const [nickname, setNickname] = useState(person?.nickname ?? "");
  const [notes, setNotes] = useState(person?.notes ?? "");
  const [day, setDay] = useState<number | string>(person?.birth_day ?? "");
  const [month, setMonth] = useState<number | string>(person?.birth_month ?? "");
  const [year, setYear] = useState<number | string>(person?.birth_year ?? "");
  const [remind, setRemind] = useState(person?.remind_birthday ?? false);
  const [isSelf, setIsSelf] = useState(person?.is_self ?? false);

  const submit = () => {
    const hasBirthday = typeof day === "number" && typeof month === "number";
    const body: PersonInput = {
      relationship: relationship.trim() || null,
      nickname: nickname.trim() || null,
      notes: notes.trim() || null,
      birthday: hasBirthday ? { day, month, year: typeof year === "number" ? year : null } : null,
      remind_birthday: remind,
      is_self: isSelf,
    };
    const done = {
      onError: notify.error,
      onSuccess: () => {
        notify.saved();
        onDone();
      },
    };
    if (person) update.mutate({ id: person.entity_id, ...body }, done);
    else create.mutate({ name: name.trim(), ...body }, done);
  };

  return (
    <form
      className="flex flex-col gap-3"
      aria-label={person ? person.name : t("people.add")}
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <DisabledReason className="block" reason={person ? t("people.nameFixed") : null}>
          <TextInput
            data-autofocus
            label={t("people.name")}
            value={name}
            disabled={!!person}
            error={errs.name}
            onChange={(e) => setName(e.currentTarget.value)}
          />
        </DisabledReason>
        <RelationshipField value={relationship} error={errs.relationship} onChange={setRelationship} />
        <TextInput
          label={t("people.nickname")}
          value={nickname}
          error={errs.nickname}
          onChange={(e) => setNickname(e.currentTarget.value)}
        />
        <div className="grid grid-cols-3 gap-2">
          <NumberInput
            label={t("people.day")}
            min={1}
            max={31}
            value={day}
            onChange={setDay}
            error={errs.birthday}
          />
          <NumberInput label={t("people.month")} min={1} max={12} value={month} onChange={setMonth} />
          <NumberInput label={t("people.year")} min={1900} max={2100} value={year} onChange={setYear} />
        </div>
      </div>
      <Textarea
        autosize
        minRows={2}
        label={t("people.notes")}
        value={notes}
        error={errs.notes}
        onChange={(e) => setNotes(e.currentTarget.value)}
      />
      <Switch
        color="accent"
        label={t("people.remind")}
        checked={remind}
        onChange={(e) => setRemind(e.currentTarget.checked)}
      />
      <Switch
        color="accent"
        label={t("people.isSelf")}
        description={t("people.isSelfHelp")}
        checked={isSelf}
        onChange={(e) => setIsSelf(e.currentTarget.checked)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!person && !name.trim()} loading={mutation.isPending}>
          {t("actions.save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function Birthdays() {
  const t = useTranslations("memory");
  const format = useFormatter();
  const list = useBirthdays();
  if (!list.data || list.data.length === 0) return null;
  return (
    <Card id="birthdays-title" title={t("people.birthdays")}>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {list.data.map((p) => (
          <li key={p.entity_id} className="flex items-center gap-3 text-sm">
            <IconCake size={16} className="text-accent" aria-hidden="true" />
            <span className="min-w-0 flex-1">{p.name}</span>
            <span className="text-xs text-muted">
              {p.next_birthday &&
                format.dateTime(new Date(`${p.next_birthday}T00:00:00Z`), {
                  day: "numeric",
                  month: "long",
                  timeZone: "UTC",
                })}
              {p.age !== null && p.age !== undefined && ` · ${t("people.turns", { age: p.age + 1 })}`}
            </span>
          </li>
        ))}
      </ul>
    </Card>
  );
}

function Duplicates() {
  const t = useTranslations("memory");
  const dups = usePeopleDuplicates();
  const merge = useMergePerson();
  const notify = useNotify();
  if (!dups.data || dups.data.length === 0) return null;
  return (
    <Card id="duplicates-title" title={t("people.duplicates")} intro={t("people.duplicatesIntro")}>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {dups.data.map((d) => (
          <li key={`${d.a}-${d.b}`} className="flex flex-wrap items-center gap-2 text-sm">
            <span className="words">
              {d.a_name} ↔ {d.b_name}
            </span>
            <Button
              size="compact-xs"
              variant="default"
              loading={merge.isPending}
              onClick={() => merge.mutate({ keep: d.a, drop: d.b }, { onError: notify.error })}
            >
              {t("people.keep", { name: d.a_name })}
            </Button>
            <Button
              size="compact-xs"
              variant="default"
              loading={merge.isPending}
              onClick={() => merge.mutate({ keep: d.b, drop: d.a }, { onError: notify.error })}
            >
              {t("people.keep", { name: d.b_name })}
            </Button>
          </li>
        ))}
      </ul>
    </Card>
  );
}
