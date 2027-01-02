"use client";

import { useDebouncedValue } from "@mantine/hooks";
import { Anchor, Button, Checkbox, Loader, SegmentedControl, TextInput, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconBell,
  IconClock,
  IconCopy,
  IconLink,
  IconLogout2,
  IconMail,
  IconMailCheck,
  IconMailForward,
  IconPencil,
  IconPlus,
  IconRefresh,
  IconSettings,
  IconUser,
  IconUserPlus,
  IconUsersGroup,
  IconX,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { can } from "@/lib/access";
import {
  useAcceptMyInvitation,
  useCreateInvitation,
  useCreateWorkspace,
  useFoundPeople,
  useInvitePerson,
  useMe,
  useMyInvitations,
  useNotificationSettings,
  useRemoveMember,
  useRenewInvitation,
  useRevokeInvitation,
  useRoles,
  useSentInvitations,
  useSetMemberRole,
  useWorkspaceMembers,
  type FoundPerson,
  type Invitation,
  type NewInvitation,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { canManage as manages, type WorkspaceLook } from "@/lib/workspaces";
import { useSure } from "@/lib/useSure";
import { Avatar } from "../Avatar";
import { DisabledReason, Fact, InfoBadge, SubmitButton, Explained } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Notice } from "../Notice";
import { GuidanceLine } from "./Guidance";
import { WorkspaceModelChoice } from "./ModelChoiceSettings";
import { WorkspaceIcon, useWorkspaceLabel } from "../WorkspaceIcon";
import { WorkspaceForm } from "./WorkspaceForm";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";
import { RoleSelect } from "../RoleSelect";
import { Select } from "../Select";

const ROLES = ["admin", "member", "viewer"] as const;
const card = "flex flex-col gap-3 rounded-2xl border border-line bg-bg p-4";

type Workspace = WorkspaceLook;

/** Who an invitation is for: the name of somebody who was found here, whose address stays theirs. */
const whom = (i: Invitation) => i.invitee_name ?? i.email ?? "";

/**
 * People (B-012): the personal workspace and the shared ones, their names, icons, members and
 * roles, and invitations.
 */
export function PeopleSettings() {
  const { data: me } = useMe();
  const [creating, setCreating] = useState(false);
  if (!me) return <PanelSkeleton />;
  const shared = me.workspaces.filter((w) => w.kind !== "personal");
  const personal = me.workspaces.find((w) => w.kind === "personal");
  return (
    <div className="flex flex-col gap-4">
      <ForMe />
      <Spaces
        personal={personal}
        shared={shared}
        me={me.user.id}
        creating={creating}
        setCreating={setCreating}
      />
      <Invitations
        shared={shared.filter(manages)}
        instanceAdmin={can(me.role, "people")}
        setsUpEmail={can(me.role, "connections")}
        onNewSpace={() => setCreating(true)}
      />
    </div>
  );
}

function ForMe() {
  const t = useTranslations("people");
  const tc = useTranslations();
  const notify = useNotify();
  const mine = useMyInvitations();
  const accept = useAcceptMyInvitation();
  const sure = useSure();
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
                onClick={() =>
                  void sure("invitationToMe", { place: i.workspace_name ?? "" }, () => decline.mutate(i.id))
                }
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

function Spaces({
  personal,
  shared,
  me,
  creating,
  setCreating,
}: {
  personal?: Workspace;
  shared: Workspace[];
  me: string;
  creating: boolean;
  setCreating: (creating: boolean) => void;
}) {
  const t = useTranslations("people");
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

/** One space: its name and icon, its instructions, its models, its members and what each may do. */
export function Space({ workspace, me }: { workspace: Workspace; me: string }) {
  const t = useTranslations("people");
  const tc = useTranslations();
  const tw = useTranslations("workspaces");
  const label = useWorkspaceLabel();
  const notify = useNotify();
  const tips = useTranslations("tips.people");
  const [editing, setEditing] = useState(false);
  const [setting, setSetting] = useState(false);
  const [inviting, setInviting] = useState(false);
  // Each time it is opened, the window begins again.
  const [times, setTimes] = useState(0);
  const name = label(workspace);
  const personal = workspace.kind === "personal";
  const members = useWorkspaceMembers(personal ? "" : workspace.id);
  const setRole = useSetMemberRole(workspace.id);
  const sure = useSure();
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
        <span className="ms-auto flex flex-wrap items-center gap-1">
          {!personal && canManage && (
            <Explained info={tips("invite")}>
              <Button
                size="compact-xs"
                variant="light"
                leftSection={<IconUserPlus size={14} aria-hidden="true" />}
                aria-label={t("inviteTo", { name })}
                onClick={() => {
                  setTimes(times + 1);
                  setInviting(true);
                }}
              >
                {t("inviteShort")}
              </Button>
            </Explained>
          )}
          {!personal && (
            <Explained info={tips("settings")}>
              <Button
                size="compact-xs"
                variant="subtle"
                color="gray"
                leftSection={<IconSettings size={14} aria-hidden="true" />}
                aria-label={t("settingsOf", { name })}
                onClick={() => setSetting(true)}
              >
                {t("settings")}
              </Button>
            </Explained>
          )}
          <DisabledReason reason={canManage ? null : tw("onlyManagers")}>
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
        </span>
      </div>
      <FormModal opened={editing} onClose={() => setEditing(false)} title={tw("editWho", { name })} size="md">
        <WorkspaceForm workspace={workspace} onDone={() => setEditing(false)} />
      </FormModal>
      {!personal && (
        <FormModal
          opened={setting}
          onClose={() => setSetting(false)}
          title={t("settingsOf", { name })}
          size="lg"
        >
          {!canManage && <Notice>{t("onlyManagers")}</Notice>}
          <div className="flex flex-col gap-4 [&>:first-child]:border-t-0 [&>:first-child]:pt-0">
            <WorkspaceModelChoice workspace={workspace} />
            <GuidanceLine place={{ kind: "space", id: workspace.id }} name={name} />
          </div>
        </FormModal>
      )}
      {!personal && canManage && (
        <InviteWindow key={times} space={workspace} opened={inviting} onClose={() => setInviting(false)} />
      )}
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
                        void sure("leaving", { place: name }, () =>
                          remove.mutate(m.user_id, {
                            onSuccess: () => notify.saved(t("left", { place: name })),
                            onError: failed,
                          }),
                        )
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
                          onClick={() =>
                            void sure("member", { name: m.display_name, place: name }, () =>
                              remove.mutate(m.user_id, { onError: failed }),
                            )
                          }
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

/** Inviting into one space (ADR-0302): somebody who has an account here, found by name, or anybody by their address. */
function InviteWindow({
  space,
  opened,
  onClose,
}: {
  space: Workspace;
  opened: boolean;
  onClose: () => void;
}) {
  const t = useTranslations("people");
  const me = useMe().data;
  const byEmail = useNotificationSettings().data?.available.email;
  const [by, setBy] = useState<"account" | "email">("account");
  const [created, setCreated] = useState<NewInvitation | null>(null);
  return (
    <FormModal
      opened={opened}
      onClose={onClose}
      title={t("inviteTo", { name: space.name })}
      guarded={created !== null}
    >
      {created ? (
        <CreatedLink created={created} onDone={onClose} />
      ) : (
        <div className="flex flex-col gap-4">
          <SegmentedControl
            fullWidth
            aria-label={t("inviteBy")}
            value={by}
            onChange={(v) => setBy(v === "email" ? "email" : "account")}
            data={[
              { value: "account", label: t("byAccount") },
              { value: "email", label: t("byEmail") },
            ]}
          />
          {by === "account" ? (
            <InviteAccount space={space} onDone={onClose} onEmail={() => setBy("email")} />
          ) : (
            <InviteForm
              space={space}
              shared={[space]}
              instanceAdmin={!!me && can(me.role, "people")}
              byEmail={byEmail}
              setsUpEmail={!!me && can(me.role, "connections")}
              onCreated={setCreated}
              onCancel={onClose}
            />
          )}
        </div>
      )}
    </FormModal>
  );
}

/** Somebody of this instance, by name: whom it finds is decided by the server, and their address is never shown. */
function InviteAccount({
  space,
  onDone,
  onEmail,
}: {
  space: Workspace;
  onDone: () => void;
  onEmail: () => void;
}) {
  const t = useTranslations("people");
  const tips = useTranslations("tips.people");
  const tc = useTranslations();
  const notify = useNotify();
  const invite = useInvitePerson(space.id);
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 300);
  const found = useFoundPeople(space.id, q);
  const [chosen, setChosen] = useState<FoundPerson | null>(null);
  const [role, setRole] = useState<string>("member");
  const errs = fieldErrors(invite.error, tc);
  const people = found.data ?? [];
  const nobody = found.isSuccess && !found.isPlaceholderData && !q && people.length === 0;
  const options = [
    // What was chosen stays in the list while something else is looked for.
    ...(chosen && !q && !people.some((p) => p.id === chosen.id) ? [chosen] : []),
    ...people,
  ].map((p) => ({
    value: p.id,
    label: p.display_name,
    icon: <Avatar name={p.display_name} avatar={p.avatar} size={22} />,
    hint: p.invited ? t("alreadyInvited") : undefined,
    disabled: p.invited,
  }));
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!chosen) return;
    invite.mutate(
      { user_id: chosen.id, role },
      {
        onSuccess: () => {
          notify.saved(t("accountInvited", { name: chosen.display_name }));
          onDone();
        },
      },
    );
  };
  if (found.isLoading) return <PanelSkeleton rows={2} />;
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("byAccount")}>
      {nobody ? (
        <Notice>{t("nobodyToFind")}</Notice>
      ) : (
        <>
          <Select
            data-autofocus
            label={t("person")}
            description={t("personAbout")}
            placeholder={t("personChoose")}
            required
            value={chosen?.id ?? null}
            data={options}
            filter={() => true}
            searchValue={search}
            onSearchChange={setSearch}
            searching={q !== search.trim() || found.isPlaceholderData}
            nothingFoundMessage={found.isError ? errorMessage(found.error, tc) : t("personNone")}
            onChange={(id) =>
              setChosen(people.find((p) => p.id === id) ?? (id === chosen?.id ? chosen : null))
            }
            error={errs.user_id && t("personNone")}
          />
          <Select
            label={t("role")}
            description={t(`rolesInfo.${role}`)}
            value={role}
            data={ROLES.map((r) => ({ value: r, label: t(`roles.${r}`) }))}
            allowDeselect={false}
            onChange={(v) => setRole(v ?? "member")}
            error={errs.role}
          />
        </>
      )}
      {invite.error && !Object.keys(errs).length && (
        <Alert color="red" variant="light">
          {errorMessage(invite.error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onDone}>
        {nobody ? (
          <Explained info={tips("byEmail")}>
            <Button onClick={onEmail}>{t("byEmail")}</Button>
          </Explained>
        ) : (
          <SubmitButton loading={invite.isPending} disabled={!chosen}>
            {t("inviteShort")}
          </SubmitButton>
        )}
      </FormActions>
    </form>
  );
}

/** What the window of invitations is about: a new one, or another link for one that waits. */
type Asked = { kind: "new" } | { kind: "link"; invitation: Invitation };

/** Invitations: the ones still waiting, and a new one for an account or a shared space. `only`: those into the spaces that are given. */
export function Invitations({
  shared,
  only = false,
  instanceAdmin,
  setsUpEmail,
  onNewSpace,
}: {
  shared: Workspace[];
  only?: boolean;
  instanceAdmin: boolean;
  setsUpEmail: boolean;
  /** Without it, a space is not made from here. */
  onNewSpace?: () => void;
}) {
  const t = useTranslations("people");
  const sent = useSentInvitations();
  const byEmail = useNotificationSettings().data?.available.email;
  const [opened, setOpened] = useState(false);
  // Kept while the window closes, so that its words do not change under the eyes.
  const [asked, setAsked] = useState<Asked>({ kind: "new" });
  const [created, setCreated] = useState<NewInvitation | null>(null);
  // The space that is alone on its screen has its own button, beside its name.
  const canInvite = !only && (instanceAdmin || shared.length > 0);
  const waiting = (sent.data ?? []).filter((i) => !only || shared.some((w) => w.id === i.workspace_id));
  if (!canInvite && !waiting.length) return null;
  const ask = (what: Asked, done: NewInvitation | null = null) => {
    setAsked(what);
    setCreated(done);
    setOpened(true);
  };
  const close = () => setOpened(false);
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
            onClick={() => ask({ kind: "new" })}
          >
            {t("invite")}
          </Button>
        )
      }
    >
      {waiting.length > 0 && (
        <Sent
          waiting={waiting}
          byEmail={byEmail}
          onNewLink={(invitation) => ask({ kind: "link", invitation })}
          onNotSent={(done) => ask({ kind: "link", invitation: done.invitation }, done)}
        />
      )}
      <FormModal
        opened={opened}
        onClose={close}
        title={asked.kind === "new" ? t("invite") : t("newLinkFor", { email: whom(asked.invitation) })}
        guarded={created !== null}
      >
        {created ? (
          <CreatedLink created={created} onDone={close} />
        ) : asked.kind === "new" ? (
          <InviteForm
            shared={shared}
            instanceAdmin={instanceAdmin}
            byEmail={byEmail}
            setsUpEmail={setsUpEmail}
            onNewSpace={
              onNewSpace &&
              (() => {
                close();
                onNewSpace();
              })
            }
            onCreated={setCreated}
            onCancel={close}
          />
        ) : (
          <NewLinkForm
            invitation={asked.invitation}
            byEmail={byEmail}
            setsUpEmail={setsUpEmail}
            onCreated={setCreated}
            onCancel={close}
          />
        )}
      </FormModal>
    </Card>
  );
}

/** Whether Bragnan sends the link itself; off, with the reason, on a server that sends no email. */
function SendByEmail({
  checked,
  onChange,
  byEmail,
  setsUpEmail,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  byEmail: boolean | undefined;
  setsUpEmail: boolean;
}) {
  const t = useTranslations("people");
  const channels = useTranslations("notificationSettings.channels");
  const openSettings = useUi((s) => s.openSettings);
  return (
    <div className="flex flex-col items-start gap-1">
      <DisabledReason reason={byEmail === false ? channels("emailUnavailable") : null}>
        <Checkbox
          label={t("sendEmail")}
          description={t("sendEmailHelp")}
          checked={checked && byEmail === true}
          disabled={!byEmail}
          onChange={(e) => onChange(e.currentTarget.checked)}
        />
      </DisabledReason>
      {byEmail === false && setsUpEmail && (
        <Anchor component="button" type="button" size="xs" onClick={() => openSettings("outgoing")}>
          {channels("emailSetUp")}
        </Anchor>
      )}
    </div>
  );
}

function InviteForm({
  space,
  shared,
  instanceAdmin,
  byEmail,
  setsUpEmail,
  onNewSpace,
  onCreated,
  onCancel,
}: {
  /** Into this one: nothing is asked about where. */
  space?: Workspace;
  shared: Workspace[];
  instanceAdmin: boolean;
  byEmail: boolean | undefined;
  setsUpEmail: boolean;
  onNewSpace?: () => void;
  onCreated: (created: NewInvitation) => void;
  onCancel: () => void;
}) {
  const t = useTranslations("people");
  const tc = useTranslations();
  const create = useCreateInvitation();
  const [email, setEmail] = useState("");
  // An account alone, when the person may make one: whoever is invited is in no space that was not chosen.
  const [place, setPlace] = useState(space?.id ?? (instanceAdmin ? "" : (shared[0]?.id ?? "")));
  const [role, setRole] = useState<string>("member");
  const [send, setSend] = useState(true);
  const roles = useRoles(instanceAdmin).data?.roles;
  const [accountRole, setAccountRole] = useState<string | null>(null);
  const member = roles?.find((r) => r.key === "member" && r.givable);
  const places = [
    ...(instanceAdmin ? [{ value: "", label: t("accountOnly") }] : []),
    ...shared.map((w) => ({ value: w.id, label: w.name })),
  ];
  const sending = send && byEmail === true;
  const errs = fieldErrors(create.error, tc);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    create.mutate(
      {
        email: email.trim(),
        workspace_id: place || null,
        role: place ? role : null,
        account_role_id: accountRole,
        send_email: sending,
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
      <div className={space ? "grid gap-3" : "grid gap-3 sm:grid-cols-2"}>
        {!space && (
          <Select
            label={t("place")}
            value={place}
            data={places}
            allowDeselect={false}
            onChange={(v) => setPlace(v ?? "")}
            error={errs.workspace_id}
          />
        )}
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
      {onNewSpace && (
        <p className="m-0 -mt-1 text-xs text-muted">
          {t("placeHelp")}{" "}
          <Anchor component="button" type="button" size="xs" onClick={onNewSpace}>
            {t("newSpace")}
          </Anchor>
        </p>
      )}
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
      <SendByEmail checked={send} onChange={setSend} byEmail={byEmail} setsUpEmail={setsUpEmail} />
      {create.error && !Object.keys(errs).length && (
        <Alert color="red" variant="light">
          {errorMessage(create.error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onCancel}>
        <SubmitButton loading={create.isPending} disabled={!email.trim()}>
          {sending ? t("sendInvitation") : t("createLink")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Another link for an invitation that waits: only a trace of the first one is kept. */
function NewLinkForm({
  invitation,
  byEmail,
  setsUpEmail,
  onCreated,
  onCancel,
}: {
  invitation: Invitation;
  byEmail: boolean | undefined;
  setsUpEmail: boolean;
  onCreated: (created: NewInvitation) => void;
  onCancel: () => void;
}) {
  const t = useTranslations("people");
  const tc = useTranslations();
  const renew = useRenewInvitation();
  const [send, setSend] = useState(true);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    renew.mutate({ id: invitation.id, send_email: send && byEmail === true }, { onSuccess: onCreated });
  };
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("newLink")}>
      <p className="m-0 text-sm">{t("newLinkHelp")}</p>
      <SendByEmail checked={send} onChange={setSend} byEmail={byEmail} setsUpEmail={setsUpEmail} />
      {renew.error && (
        <Alert color="red" variant="light">
          {Object.values(fieldErrors(renew.error, tc))[0] ?? errorMessage(renew.error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onCancel}>
        <SubmitButton loading={renew.isPending}>{t("newLinkMake")}</SubmitButton>
      </FormActions>
    </form>
  );
}

/** The new link, shown this one time, and what became of its email. */
function CreatedLink({ created, onDone }: { created: NewInvitation; onDone: () => void }) {
  const t = useTranslations("people");
  const tc = useTranslations("common");
  const errors = useTranslations("errors.fields");
  const channels = useTranslations("notificationSettings.channels");
  const notify = useNotify();
  const email = whom(created.invitation);
  const failed = created.email && !created.email.sent;
  const reason = created.email?.reason ?? "";
  return (
    <div className="flex flex-col gap-3" role="status">
      {created.email?.sent ? (
        <Alert color="teal" variant="light" icon={<IconMailCheck aria-hidden="true" />}>
          {t("emailSent", { email })}
        </Alert>
      ) : (
        <b className="text-sm">{t("linkReady", { email })}</b>
      )}
      {failed && (
        <Alert
          color="orange"
          variant="light"
          icon={<IconMail aria-hidden="true" />}
          title={t("emailNotSent")}
        >
          {reason === "unavailable"
            ? channels("emailUnavailable")
            : errors.has(reason)
              ? errors(reason)
              : errors("protocol")}
        </Alert>
      )}
      <span className="text-sm text-muted">{created.email?.sent ? t("linkToo") : t("linkHelp")}</span>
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

function Sent({
  waiting,
  byEmail,
  onNewLink,
  onNotSent,
}: {
  waiting: Invitation[];
  byEmail: boolean | undefined;
  onNewLink: (invitation: Invitation) => void;
  /** The email did not leave, and the link before it is gone: the new one is shown. */
  onNotSent: (created: NewInvitation) => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("people");
  const tc = useTranslations();
  const channels = useTranslations("notificationSettings.channels");
  const format = useFormatter();
  const notify = useNotify();
  const sure = useSure();
  const revoke = useRevokeInvitation();
  const renew = useRenewInvitation();
  const day = (date: string) => format.dateTime(new Date(date), { dateStyle: "medium" });
  const again = (i: Invitation) =>
    renew.mutate(
      { id: i.id, send_email: true },
      {
        onSuccess: (done) =>
          done.email?.sent ? notify.saved(t("emailSent", { email: whom(i) })) : onNotSent(done),
        onError: (e) => notify.warn(Object.values(fieldErrors(e, tc))[0] ?? errorMessage(e, tc)),
      },
    );
  return (
    <div className="flex flex-col gap-2">
      <h4 id="people-sent" className="m-0 text-[13px] font-semibold">
        {t("sent")}
      </h4>
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-labelledby="people-sent">
        {waiting.map((i) => (
          <li key={i.id} className="flex flex-col gap-2 rounded-xl border border-line bg-surface p-3">
            <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
              <span className="min-w-0 break-words text-sm font-medium">{whom(i)}</span>
              <span className="flex flex-wrap items-center gap-1">
                {!i.invitee_id && (
                  <>
                    <DisabledReason reason={byEmail === false ? channels("emailUnavailable") : null}>
                      <Tooltip label={t("sendAgainHelp")} multiline maw={280} disabled={!byEmail}>
                        <Button
                          size="compact-xs"
                          variant="subtle"
                          leftSection={<IconMailForward size={14} aria-hidden="true" />}
                          disabled={!byEmail}
                          loading={renew.isPending && renew.variables?.id === i.id}
                          onClick={() => again(i)}
                        >
                          {t("sendAgain")}
                        </Button>
                      </Tooltip>
                    </DisabledReason>
                    <Explained info={tips("newLink")}>
                      <Button
                        size="compact-xs"
                        variant="subtle"
                        leftSection={<IconRefresh size={14} aria-hidden="true" />}
                        onClick={() => onNewLink(i)}
                      >
                        {t("newLink")}
                      </Button>
                    </Explained>
                  </>
                )}
                <Button
                  size="compact-xs"
                  variant="subtle"
                  color="red"
                  leftSection={<IconX size={14} aria-hidden="true" />}
                  loading={revoke.isPending && revoke.variables === i.id}
                  onClick={() =>
                    void sure(i.invitee_id ? "invitationHere" : "invitation", { name: whom(i) }, () =>
                      revoke.mutate(i.id),
                    )
                  }
                >
                  {t("revoke")}
                </Button>
              </span>
            </div>
            <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted">
              <Fact icon={i.workspace_name ? IconUsersGroup : IconUser} info={t("whereTo")}>
                {i.workspace_name
                  ? t("sentTo", { place: i.workspace_name, role: t(`roles.${i.role}`) })
                  : t("accountOnly")}
              </Fact>
              <Fact icon={IconClock} info={t(i.invitee_id ? "expiresAccountHelp" : "expiresHelp")}>
                {t("expires", { date: day(i.expires_at) })}
              </Fact>
              {i.invitee_id ? (
                <Fact icon={IconBell} info={t("toldHereHelp")}>
                  {t("toldHere")}
                </Fact>
              ) : i.emailed_at ? (
                <Fact icon={IconMailCheck} info={t("emailedHelp")}>
                  {t("emailed", { date: day(i.emailed_at) })}
                </Fact>
              ) : (
                <Fact icon={IconLink} info={t("notEmailedHelp")}>
                  {t("notEmailed")}
                </Fact>
              )}
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}
