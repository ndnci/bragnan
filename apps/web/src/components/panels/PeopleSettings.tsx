"use client";

import { Alert, Button, Loader, SegmentedControl, TextInput, Tooltip } from "@mantine/core";
import { IconCopy, IconLogout2, IconPencil, IconPlus, IconUserPlus, IconX } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { can } from "@/lib/access";
import {
  useAcceptMyInvitation,
  useCreateInvitation,
  useCreateWorkspace,
  useMe,
  useMyInvitations,
  useRemoveMember,
  useRevokeInvitation,
  useRoles,
  useSentInvitations,
  useSetMemberRole,
  useWorkspaceMembers,
  type Invitation,
  type NewInvitation,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { canManage as manages, type WorkspaceLook } from "@/lib/workspaces";
import { Avatar } from "../Avatar";
import { DisabledReason, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { WorkspaceModelChoice } from "./ModelChoiceSettings";
import { WorkspaceIcon, useWorkspaceLabel } from "../WorkspaceIcon";
import { WorkspaceForm } from "./WorkspaceForm";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";
import { RoleSelect } from "../RoleSelect";
import { Select } from "../Select";

const ROLES = ["admin", "member", "viewer"] as const;
const card = "flex flex-col gap-3 rounded-2xl border border-line bg-bg p-4";

type Workspace = WorkspaceLook;

/**
 * People (B-012): the personal workspace and the shared ones, their names, icons, members and
 * roles, and invitations.
 */
export function PeopleSettings() {
  const { data: me } = useMe();
  if (!me) return <PanelSkeleton />;
  const shared = me.workspaces.filter((w) => w.kind !== "personal");
  const personal = me.workspaces.find((w) => w.kind === "personal");
  return (
    <div className="flex flex-col gap-4">
      <ForMe />
      <Spaces personal={personal} shared={shared} me={me.user.id} />
      <Invitations shared={shared.filter(manages)} instanceAdmin={can(me.role, "people")} />
    </div>
  );
}

function ForMe() {
  const t = useTranslations("people");
  const tc = useTranslations();
  const notify = useNotify();
  const mine = useMyInvitations();
  const accept = useAcceptMyInvitation();
  const decline = useRevokeInvitation();
  if (!mine.data?.length) return null;
  return (
    <section className={card} aria-labelledby="people-for-me">
      <h3 id="people-for-me" className="m-0 text-[15px] font-semibold">
        {t("forMe")}
      </h3>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {mine.data.map((i) => (
          <li
            key={i.id}
            className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-line bg-surface px-3 py-2"
          >
            <span className="text-sm">
              {t("invitedYou", {
                name: i.invited_by_name ?? "",
                place: i.workspace_name ?? t("thisInstance"),
                role: t(`roles.${i.role}`),
              })}
            </span>
            <span className="flex gap-2">
              <Button
                size="xs"
                loading={accept.isPending && accept.variables?.id === i.id}
                onClick={() =>
                  accept.mutate(
                    { id: i.id },
                    {
                      onSuccess: () => notify.saved(t("joined", { place: i.workspace_name ?? "" })),
                      onError: (e) => notify.warn(errorMessage(e, tc)),
                    },
                  )
                }
              >
                {t("accept")}
              </Button>
              <Button
                size="xs"
                variant="default"
                loading={decline.isPending && decline.variables === i.id}
                onClick={() => decline.mutate(i.id)}
              >
                {t("decline")}
              </Button>
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Spaces({ personal, shared, me }: { personal?: Workspace; shared: Workspace[]; me: string }) {
  const t = useTranslations("people");
  const [creating, setCreating] = useState(false);
  return (
    <Card
      id="people-spaces"
      title={t("spaces")}
      intro={t("spacesIntro")}
      actions={
        <Button
          size="xs"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() => setCreating(true)}
        >
          {t("newSpace")}
        </Button>
      }
    >
      {personal && <Space workspace={personal} me={me} />}
      {shared.length === 0 ? (
        <Empty>{t("noSpaces")}</Empty>
      ) : (
        shared.map((w) => <Space key={w.id} workspace={w} me={me} />)
      )}
      <FormModal opened={creating} onClose={() => setCreating(false)} title={t("newSpace")}>
        <NewSpace onDone={() => setCreating(false)} />
      </FormModal>
    </Card>
  );
}

function NewSpace({ onDone }: { onDone: () => void }) {
  const t = useTranslations("people");
  const tc = useTranslations();
  const notify = useNotify();
  const create = useCreateWorkspace();
  const [name, setName] = useState("");
  const [kind, setKind] = useState<"family" | "team">("family");
  const errs = fieldErrors(create.error, tc);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    create.mutate(
      { name: name.trim(), kind },
      {
        onSuccess: () => {
          notify.saved();
          onDone();
        },
      },
    );
  };
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("newSpace")}>
      <TextInput
        data-autofocus
        label={t("spaceName")}
        required
        maxLength={120}
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
        error={errs.name}
      />
      <SegmentedControl
        size="xs"
        className="self-start"
        aria-label={t("spaceKind")}
        value={kind}
        onChange={(v) => setKind(v as "family" | "team")}
        data={(["family", "team"] as const).map((k) => ({ value: k, label: t(`kinds.${k}`) }))}
      />
      {create.error && !errs.name && (
        <Alert color="red" variant="light">
          {errorMessage(create.error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onDone}>
        <SubmitButton loading={create.isPending} disabled={!name.trim()}>
          {t("create")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function Space({ workspace, me }: { workspace: Workspace; me: string }) {
  const t = useTranslations("people");
  const tc = useTranslations();
  const tw = useTranslations("workspaces");
  const label = useWorkspaceLabel();
  const notify = useNotify();
  const [editing, setEditing] = useState(false);
  const name = label(workspace);
  const personal = workspace.kind === "personal";
  const members = useWorkspaceMembers(personal ? "" : workspace.id);
  const setRole = useSetMemberRole(workspace.id);
  const remove = useRemoveMember(workspace.id);
  const canManage = manages(workspace);
  const isOwner = workspace.role === "owner";
  const roleOptions = (isOwner ? (["owner", ...ROLES] as const) : ROLES).map((r) => ({
    value: r,
    label: t(`roles.${r}`),
  }));
  const failed = (e: unknown) => notify.warn(Object.values(fieldErrors(e, tc))[0] ?? errorMessage(e, tc));
  const kind = workspace.kind as "personal" | "family" | "team";

  return (
    <div
      className="flex flex-col gap-2 rounded-xl border border-line bg-surface p-3"
      role="group"
      aria-label={name}
    >
      <div className="flex flex-wrap items-center gap-2">
        <WorkspaceIcon workspace={workspace} size={28} />
        <span className="min-w-0 truncate text-sm font-semibold">{name}</span>
        <InfoBadge info={t(`kindsInfo.${kind}`)} variant="light" color="gray" size="sm">
          {t(`kinds.${kind}`)}
        </InfoBadge>
        {!personal && (
          <span className="text-xs text-muted">{t("yourRole", { role: t(`roles.${workspace.role}`) })}</span>
        )}
        <DisabledReason className="ms-auto inline-flex" reason={canManage ? null : tw("onlyManagers")}>
          <Button
            size="compact-xs"
            variant="subtle"
            color="gray"
            leftSection={<IconPencil size={14} aria-hidden="true" />}
            aria-label={tw("editWho", { name })}
            disabled={!canManage}
            onClick={() => setEditing(true)}
          >
            {tw("edit")}
          </Button>
        </DisabledReason>
      </div>
      <FormModal opened={editing} onClose={() => setEditing(false)} title={tw("editWho", { name })} size="md">
        <WorkspaceForm workspace={workspace} onDone={() => setEditing(false)} />
      </FormModal>
      {!personal && <WorkspaceModelChoice workspace={workspace} />}
      {personal ? null : members.isLoading ? (
        <Loader size="xs" />
      ) : (
        <ul className="m-0 flex list-none flex-col gap-1 p-0" aria-label={t("members", { name })}>
          {members.data?.map((m) => {
            const self = m.user_id === me;
            // Admins manage members and viewers; only owners touch other owners and admins' roles above theirs.
            const editable = canManage && !self && (isOwner || m.role !== "owner");
            return (
              <li key={m.user_id} className="flex flex-wrap items-center justify-between gap-2 py-1">
                <span className="flex min-w-0 items-center gap-2 text-sm">
                  <Avatar name={m.display_name} avatar={m.avatar} size={28} />
                  <span className="min-w-0">
                    <span className="font-medium">{m.display_name}</span>{" "}
                    <span className="break-all text-muted">{m.email}</span>
                  </span>
                </span>
                <span className="flex items-center gap-2">
                  {editable ? (
                    <Select
                      size="xs"
                      w={130}
                      aria-label={t("roleOf", { name: m.display_name })}
                      value={m.role}
                      data={roleOptions}
                      allowDeselect={false}
                      onChange={(role) =>
                        role &&
                        role !== m.role &&
                        setRole.mutate(
                          { user: m.user_id, role },
                          { onSuccess: () => notify.saved(t("roleChanged")), onError: failed },
                        )
                      }
                    />
                  ) : (
                    <InfoBadge info={t(`rolesInfo.${m.role}`)} variant="light" color="gray">
                      {t(`roles.${m.role}`)}
                    </InfoBadge>
                  )}
                  {self ? (
                    <Button
                      size="xs"
                      variant="subtle"
                      color="red"
                      leftSection={<IconLogout2 size={14} aria-hidden="true" />}
                      onClick={() =>
                        remove.mutate(m.user_id, {
                          onSuccess: () => notify.saved(t("left", { place: name })),
                          onError: failed,
                        })
                      }
                    >
                      {t("leave")}
                    </Button>
                  ) : (
                    editable && (
                      <Tooltip label={t("removeWho", { name: m.display_name })}>
                        <Button
                          size="xs"
                          variant="subtle"
                          color="red"
                          aria-label={t("removeWho", { name: m.display_name })}
                          onClick={() => remove.mutate(m.user_id, { onError: failed })}
                        >
                          <IconX size={14} aria-hidden="true" />
                        </Button>
                      </Tooltip>
                    )
                  )}
                </span>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

/** Invitations: the ones still waiting, and a new one for an account or a shared space. */
function Invitations({ shared, instanceAdmin }: { shared: Workspace[]; instanceAdmin: boolean }) {
  const t = useTranslations("people");
  const sent = useSentInvitations();
  const [inviting, setInviting] = useState(false);
  const [created, setCreated] = useState<NewInvitation | null>(null);
  const canInvite = instanceAdmin || shared.length > 0;
  const waiting = sent.data ?? [];
  if (!canInvite && !waiting.length) return null;
  return (
    <Card
      id="people-invite"
      title={t("invitations")}
      intro={t("inviteIntro")}
      actions={
        canInvite && (
          <Button
            size="xs"
            leftSection={<IconUserPlus size={14} aria-hidden="true" />}
            onClick={() => {
              setCreated(null);
              setInviting(true);
            }}
          >
            {t("invite")}
          </Button>
        )
      }
    >
      {waiting.length > 0 && <Sent waiting={waiting} />}
      <FormModal
        opened={inviting}
        onClose={() => setInviting(false)}
        title={t("invite")}
        guarded={created !== null}
      >
        {created ? (
          <CreatedLink created={created} onDone={() => setInviting(false)} />
        ) : (
          <InviteForm
            shared={shared}
            instanceAdmin={instanceAdmin}
            onCreated={setCreated}
            onCancel={() => setInviting(false)}
          />
        )}
      </FormModal>
    </Card>
  );
}

function InviteForm({
  shared,
  instanceAdmin,
  onCreated,
  onCancel,
}: {
  shared: Workspace[];
  instanceAdmin: boolean;
  onCreated: (created: NewInvitation) => void;
  onCancel: () => void;
}) {
  const t = useTranslations("people");
  const tc = useTranslations();
  const create = useCreateInvitation();
  const [email, setEmail] = useState("");
  const [place, setPlace] = useState(shared[0]?.id ?? "");
  const [role, setRole] = useState<string>("member");
  const roles = useRoles(instanceAdmin).data?.roles;
  const [accountRole, setAccountRole] = useState<string | null>(null);
  const member = roles?.find((r) => r.key === "member" && r.givable);
  const places = [
    ...shared.map((w) => ({ value: w.id, label: w.name })),
    ...(instanceAdmin ? [{ value: "", label: t("accountOnly") }] : []),
  ];
  const errs = fieldErrors(create.error, tc);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    create.mutate(
      {
        email: email.trim(),
        workspace_id: place || null,
        role: place ? role : null,
        account_role_id: accountRole,
      },
      { onSuccess: onCreated },
    );
  };

  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("invite")}>
      <TextInput
        data-autofocus
        type="email"
        label={t("email")}
        required
        autoComplete="off"
        value={email}
        onChange={(e) => setEmail(e.currentTarget.value)}
        error={errs.email}
      />
      <div className="grid gap-3 sm:grid-cols-2">
        <Select
          label={t("place")}
          value={place}
          data={places}
          allowDeselect={false}
          onChange={(v) => setPlace(v ?? "")}
          error={errs.workspace_id}
        />
        {place && (
          <Select
            label={t("role")}
            value={role}
            data={ROLES.map((r) => ({ value: r, label: t(`roles.${r}`) }))}
            allowDeselect={false}
            onChange={(v) => setRole(v ?? "member")}
            error={errs.role}
          />
        )}
      </div>
      {instanceAdmin && roles && (
        <RoleSelect
          label={t("accountRole")}
          description={t("accountRoleHelp")}
          roles={roles}
          value={accountRole ?? member?.id ?? null}
          onChange={setAccountRole}
          error={errs.account_role_id}
        />
      )}
      {create.error && !Object.keys(errs).length && (
        <Alert color="red" variant="light">
          {errorMessage(create.error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onCancel}>
        <SubmitButton loading={create.isPending} disabled={!email.trim()}>
          {t("createLink")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** The new invitation's link, shown this one time. */
function CreatedLink({ created, onDone }: { created: NewInvitation; onDone: () => void }) {
  const t = useTranslations("people");
  const tc = useTranslations("common");
  const notify = useNotify();
  return (
    <div className="flex flex-col gap-3" role="status">
      <b className="text-sm">{t("linkReady", { email: created.invitation.email })}</b>
      <span className="text-sm text-muted">{t("linkHelp")}</span>
      <div className="flex items-stretch gap-2">
        <code
          className="min-w-0 flex-1 break-all rounded-lg border border-line bg-surface px-2 py-1.5 text-xs"
          data-testid="invitation-link"
        >
          {created.link}
        </code>
        <Button
          size="compact-sm"
          variant="default"
          // As tall as the address beside it, on one line or several.
          className="h-auto shrink-0"
          leftSection={<IconCopy size={14} aria-hidden="true" />}
          onClick={() =>
            void navigator.clipboard.writeText(created.link).then(
              () => notify.saved(t("copied")),
              () => notify.warn(t("copyFailed")),
            )
          }
        >
          {t("copyLink")}
        </Button>
      </div>
      <Button className="self-end" onClick={onDone}>
        {tc("done")}
      </Button>
    </div>
  );
}

function Sent({ waiting }: { waiting: Invitation[] }) {
  const t = useTranslations("people");
  const format = useFormatter();
  const revoke = useRevokeInvitation();
  return (
    <div className="flex flex-col gap-2">
      <h4 id="people-sent" className="m-0 text-[13px] font-semibold">
        {t("sent")}
      </h4>
      <ul className="m-0 flex list-none flex-col gap-1 p-0" aria-labelledby="people-sent">
        {waiting.map((i) => (
          <li key={i.id} className="flex flex-wrap items-center justify-between gap-2 py-1">
            <span className="min-w-0 text-sm">
              <span className="break-all font-medium">{i.email}</span>{" "}
              <span className="text-muted">
                {i.workspace_name
                  ? t("sentTo", { place: i.workspace_name, role: t(`roles.${i.role}`) })
                  : t("accountOnly")}
                {" · "}
                {t("expires", { date: format.dateTime(new Date(i.expires_at), { dateStyle: "medium" }) })}
              </span>
            </span>
            <Button
              size="compact-xs"
              variant="subtle"
              color="red"
              loading={revoke.isPending && revoke.variables === i.id}
              onClick={() => revoke.mutate(i.id)}
            >
              {t("revoke")}
            </Button>
          </li>
        ))}
      </ul>
    </div>
  );
}
