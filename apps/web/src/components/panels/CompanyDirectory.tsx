"use client";

import type { Schemas } from "@bragnan/sdk";
import { ActionIcon, Button, PasswordInput, TextInput, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconArrowDown, IconArrowUp, IconKey, IconPencil, IconPlus, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { opens, useRoleName } from "@/lib/access";
import {
  useCompanyDirectory,
  useMakeDirectoryKey,
  useMe,
  useRevokeDirectoryKey,
  useRoles,
  useSaveGroupRoles,
} from "@/lib/api";
import { confirmAction } from "@/lib/confirm";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { Command } from "../Copy";
import { GuideLink, InfoBadge, SubmitButton, DisabledReason, Explained } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { RoleSelect } from "../RoleSelect";
import { Select } from "../Select";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

type Directory = Schemas["CompanyDirectory"];
type GroupRole = Schemas["GroupRole"];
type Role = Schemas["Role"];

/**
 * Administration → Members → Company directory (ADR-0208): the roles that the groups of a company give, and the key with which its
 * directory keeps the accounts here.
 */
export function CompanyDirectory() {
  const t = useTranslations("directory");
  const directory = useCompanyDirectory();
  const roles = useRoles();
  return (
    <Card
      id="company-directory"
      title={t("title")}
      intro={t("intro")}
      actions={<GuideLink page="docs/operations/company-directory" />}
    >
      {!directory.data || !roles.data ? (
        <ListSkeleton rows={3} />
      ) : (
        <>
          <Groups directory={directory.data} roles={roles.data.roles} />
          <Key directory={directory.data} />
        </>
      )}
    </Card>
  );
}

/** What the window of a group is open on: its place in the list, or a new one. */
type Open = { at: number | null };

function Groups({ directory: d, roles }: { directory: Directory; roles: Role[] }) {
  const t = useTranslations("directory");
  const tc = useTranslations();
  const name = useRoleName();
  const save = useSaveGroupRoles();
  const notify = useNotify();
  const [open, setOpen] = useState<Open | null>(null);
  const roleOf = (g: GroupRole) => roles.find((r) => r.id === g.role_id);
  const put = (groups: GroupRole[]) =>
    save.mutate(groups, { onError: (e) => notify.warn(errorMessage(e, tc)) });
  const move = (at: number, by: -1 | 1) => {
    const list = [...d.groups];
    const [moved] = list.splice(at, 1);
    if (moved) list.splice(at + by, 0, moved);
    put(list);
  };
  return (
    <section aria-labelledby="directory-groups" className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 id="directory-groups" className="m-0 text-[13px] font-semibold">
          {t("groups")}
        </h4>
        <Button
          size="xs"
          variant="default"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() => setOpen({ at: null })}
        >
          {t("add")}
        </Button>
      </div>
      <p className="m-0 text-xs text-muted">{t("groupsIntro")}</p>
      {d.groups.length === 0 ? (
        <Empty>{t("noGroups")}</Empty>
      ) : (
        <ol className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("groups")}>
          {d.groups.map((g, i) => {
            const role = roleOf(g);
            // A role that allows more than one's own is neither given nor taken away.
            const mine = role?.givable ?? false;
            return (
              <li
                key={g.name}
                className="flex flex-wrap items-center gap-2 rounded-xl border border-line bg-surface px-3 py-2"
              >
                <div className="words flex flex-wrap items-center gap-2">
                  <span className="text-sm font-medium [overflow-wrap:anywhere]">{g.name}</span>
                  {role && (
                    <InfoBadge
                      info={t("gives", { group: g.name, role: name(role) })}
                      size="sm"
                      variant="light"
                      tt="none"
                    >
                      {name(role)}
                    </InfoBadge>
                  )}
                </div>
                <span className="flex gap-1">
                  <Act
                    label={t("up", { group: g.name })}
                    icon={IconArrowUp}
                    off={i === 0}
                    waits={save.isPending}
                    onClick={() => move(i, -1)}
                  />
                  <Act
                    label={t("down", { group: g.name })}
                    icon={IconArrowDown}
                    off={i === d.groups.length - 1}
                    waits={save.isPending}
                    onClick={() => move(i, 1)}
                  />
                  <Act
                    label={t(mine ? "change" : "aboveYou", { group: g.name })}
                    icon={IconPencil}
                    off={!mine}
                    waits={save.isPending}
                    onClick={() => setOpen({ at: i })}
                  />
                  <Act
                    label={t(mine ? "remove" : "aboveYou", { group: g.name })}
                    icon={IconTrash}
                    off={!mine}
                    waits={save.isPending}
                    onClick={() => put(d.groups.filter((_, j) => j !== i))}
                  />
                </span>
              </li>
            );
          })}
        </ol>
      )}
      <FormModal
        opened={!!open}
        onClose={() => setOpen(null)}
        title={t(open?.at == null ? "add" : "edit")}
        size="md"
      >
        {open && <GroupForm directory={d} roles={roles} at={open.at} onDone={() => setOpen(null)} />}
      </FormModal>
    </section>
  );
}

function Act({
  label,
  icon: ActIcon,
  off,
  waits,
  onClick,
}: {
  label: string;
  icon: typeof IconTrash;
  /** The first one cannot go up; for a role above one's own, the label says it. */
  off: boolean;
  waits: boolean;
  onClick: () => void;
}) {
  return (
    <DisabledReason reason={off ? label : null}>
      <Tooltip label={label} disabled={off}>
        <ActionIcon
          variant="subtle"
          color="gray"
          aria-label={label}
          disabled={off || waits}
          onClick={onClick}
        >
          <ActIcon size={16} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
    </DisabledReason>
  );
}

function GroupForm({
  directory: d,
  roles,
  at,
  onDone,
}: {
  directory: Directory;
  roles: Role[];
  at: number | null;
  onDone: () => void;
}) {
  const t = useTranslations("directory");
  const tc = useTranslations();
  const save = useSaveGroupRoles();
  const notify = useNotify();
  const now = at === null ? undefined : d.groups[at];
  const [group, setGroup] = useState(now?.name ?? "");
  const [role, setRole] = useState<string | null>(now?.role_id ?? null);
  const errs = fieldErrors(save.error, tc);
  const field = {
    label: t("group"),
    description: t("groupHelp"),
    required: true,
    value: group,
    error: errs.name,
    "data-autofocus": true,
  };
  return (
    <form
      className="flex flex-col gap-4"
      aria-label={t(now ? "edit" : "add")}
      onSubmit={(e) => {
        e.preventDefault();
        if (!role) return;
        const one = { name: group.trim(), role_id: role };
        save.mutate(at === null ? [...d.groups, one] : d.groups.map((g, i) => (i === at ? one : g)), {
          onSuccess: () => {
            notify.saved();
            onDone();
          },
        });
      }}
    >
      {d.known_groups.length > 0 ? (
        // Those the directory keeps here; a group told only at the sign-in is typed.
        <Select
          {...field}
          creatable
          data={d.known_groups.map((g) => ({ value: g, label: g }))}
          onChange={(v) => setGroup(v ?? "")}
        />
      ) : (
        <TextInput
          {...field}
          maxLength={500}
          spellCheck={false}
          onChange={(e) => setGroup(e.currentTarget.value)}
        />
      )}
      <RoleSelect
        label={t("role")}
        // Who runs the instance is not decided elsewhere.
        roles={roles.filter((r) => r.key !== "owner")}
        value={role}
        onChange={setRole}
        error={errs.role_id}
      />
      {save.error && !errs.name && !errs.role_id && (
        <Alert color="red" variant="light">
          {errorMessage(save.error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!group.trim() || !role} loading={save.isPending}>
          {t("save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** The accounts themselves, by SCIM: the address and the key to give the directory. */
function Key({ directory: d }: { directory: Directory }) {
  const tips = useTranslations("tips");
  const t = useTranslations("directory");
  const tc = useTranslations();
  const format = useFormatter();
  const role = useMe().data?.role;
  const openSettings = useUi((s) => s.openSettings);
  const revoke = useRevokeDirectoryKey();
  const notify = useNotify();
  const [making, setMaking] = useState(false);
  // As it was when the window opened: the list has the new key before the window has shown it.
  const [replacing, setReplacing] = useState(false);
  const [made, setMade] = useState<string | null>(null);
  const date = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "medium" });
  const k = d.key;
  const close = () => setMaking(false);
  const takeAway = async () => {
    if (!(await confirmAction({ message: t("revokeConfirm"), confirmLabel: t("revoke") }))) return;
    revoke.mutate(undefined, {
      onSuccess: () => notify.saved(t("revoked")),
      onError: (e) => notify.warn(errorMessage(e, tc)),
    });
  };
  return (
    <section aria-labelledby="directory-accounts" className="flex flex-col gap-2">
      <h4 id="directory-accounts" className="m-0 text-[13px] font-semibold">
        {t("accounts")}
      </h4>
      <p className="m-0 text-xs text-muted">{t("accountsIntro")}</p>
      {!d.on && (
        <Alert color="gray" variant="light">
          <div className="flex flex-col items-start gap-2">
            {t(opens(role, "features") ? "off" : "offForYou")}
            {opens(role, "features") && (
              <Button size="xs" variant="default" onClick={() => openSettings("features")}>
                {t("turnOn")}
              </Button>
            )}
          </div>
        </Alert>
      )}
      {(d.on || k) && (
        <div className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-3 text-sm">
          <div className="flex flex-col gap-1">
            <b className="text-[13px] font-medium">{t("address")}</b>
            <Command>{d.address}</Command>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="min-w-0 text-[13px]">
              {k ? (
                <>
                  <code className="text-xs">{k.hint}</code>{" "}
                  <span className="text-muted">
                    {t("madeBy", { name: k.created_by, date: date(k.created_at) })}
                    {" · "}
                    {k.last_used_at ? t("lastUsed", { date: date(k.last_used_at) }) : t("neverUsed")}
                  </span>
                </>
              ) : (
                <span className="text-muted">{t("noKey")}</span>
              )}
            </span>
            <span className="flex flex-wrap gap-2">
              {d.on && (
                <Explained info={tips(k ? "directory.replace" : "directory.make")}>
                  <Button
                    size="xs"
                    variant={k ? "default" : "filled"}
                    leftSection={<IconKey size={14} aria-hidden="true" />}
                    onClick={() => {
                      setMade(null);
                      setReplacing(Boolean(k));
                      setMaking(true);
                    }}
                  >
                    {t(k ? "replace" : "make")}
                  </Button>
                </Explained>
              )}
              {k && (
                <Explained info={tips("directory.revoke")}>
                  <Button
                    size="xs"
                    variant="subtle"
                    color="red"
                    loading={revoke.isPending}
                    onClick={() => void takeAway()}
                  >
                    {t("revoke")}
                  </Button>
                </Explained>
              )}
            </span>
          </div>
          {k?.stopped && (
            <Alert color="yellow" variant="light">
              {t("stopped", { name: k.created_by })}
            </Alert>
          )}
        </div>
      )}
      <FormModal
        opened={making}
        onClose={close}
        title={t(replacing ? "replace" : "make")}
        guarded={made !== null}
      >
        {made ? (
          <div className="flex flex-col gap-3" role="status">
            <p className="m-0 text-sm">{t("keyHelp")}</p>
            <Command>{made}</Command>
            <Button className="self-end" onClick={close}>
              {t("done")}
            </Button>
          </div>
        ) : (
          <MakeKey directory={d} replacing={replacing} onCancel={close} onMade={setMade} />
        )}
      </FormModal>
    </section>
  );
}

function MakeKey({
  directory: d,
  replacing,
  onCancel,
  onMade,
}: {
  directory: Directory;
  replacing: boolean;
  onCancel: () => void;
  onMade: (key: string) => void;
}) {
  const t = useTranslations("directory");
  const to = useTranslations("options");
  const tc = useTranslations();
  const make = useMakeDirectoryKey();
  const [password, setPassword] = useState("");
  const errs = fieldErrors(make.error, tc);
  const asks = d.needs_password && d.has_password;
  // Signed in without a password, too long ago: only a new sign-in proves who it is.
  if (d.needs_password && !d.has_password)
    return (
      <div className="flex flex-col gap-4">
        <p className="m-0 text-sm">{to("signInAgain")}</p>
        <FormActions onCancel={onCancel}>{null}</FormActions>
      </div>
    );
  const submit = (e: FormEvent) => {
    e.preventDefault();
    make.mutate(asks ? password : null, { onSuccess: (r) => onMade(r.key) });
  };
  return (
    <form className="flex flex-col gap-4" onSubmit={submit} aria-label={t("make")}>
      <p className="m-0 text-sm">{t(replacing ? "replaceHelp" : "makeHelp")}</p>
      {asks && (
        <PasswordInput
          data-autofocus
          label={to("password")}
          autoComplete="current-password"
          required
          value={password}
          error={errs.password}
          onChange={(e) => setPassword(e.currentTarget.value)}
        />
      )}
      {make.error && !errs.password && (
        <Alert color="red" variant="light">
          {errorMessage(make.error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onCancel}>
        <SubmitButton disabled={asks && !password} loading={make.isPending}>
          {t(replacing ? "replace" : "make")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
