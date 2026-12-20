"use client";

import {
  ActionIcon,
  Alert,
  Button,
  CopyButton,
  Pagination,
  Textarea,
  TextInput,
  Tooltip,
} from "@mantine/core";
import {
  IconArrowDownLeft,
  IconArrowUpRight,
  IconAt,
  IconCheck,
  IconClockHour4,
  IconCopy,
  IconPaperclip,
  IconPencil,
  IconPlus,
  IconTrash,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { DisabledReason, InfoBadge, SubmitButton } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import { useCan } from "@/lib/access";
import {
  useCreateAddress,
  useMe,
  useMyAddresses,
  useMyMessage,
  useMyMessages,
  useRemoveAddress,
  useSendFromAddress,
  type OwnAddress,
  type OwnAddresses,
  type OwnMessage,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { Card, Empty, ListSkeleton, PanelSkeleton, useNotify } from "./ui";
import { Select } from "../Select";

/** How long a temporary address may receive, in hours. */
const LIFETIMES = [1, 24, 168, 720] as const;

/** A key the server sends a message once for, kept while the form is open. */
function newKey() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

/** My Bragnan → My addresses (ADR-0074): addresses on this server's own domain. */
export function MyAddresses() {
  const tc = useTranslations();
  const mine = useMyAddresses();
  if (mine.isPending) return <PanelSkeleton />;
  if (mine.isError) return <Alert color="red">{errorMessage(mine.error, tc)}</Alert>;
  const m = mine.data;
  if (m.unavailable || !m.domain) return <Unavailable why={m.unavailable ?? "no_domain"} />;
  const main = m.addresses.find((a) => a.kind === "main");
  if (!main) return <ChooseMain domain={m.domain} />;
  return (
    <div className="flex flex-col gap-4">
      <Addresses mine={m} domain={m.domain} />
      <Inbox addresses={m.addresses} />
    </div>
  );
}

function Unavailable({ why }: { why: "not_installed" | "no_domain" }) {
  const t = useTranslations("addresses.mine");
  const me = useMe();
  const openSettings = useUi((s) => s.openSettings);
  const admin = useCan("connections");
  return (
    <Card
      id="addresses-mine"
      title={t("title")}
      intro={t(admin ? `unavailable.${why}Admin` : `unavailable.${why}`)}
      actions={
        admin && (
          <Button
            size="xs"
            onClick={() => openSettings(why === "not_installed" ? "server" : "addressDomain")}
          >
            {t(why === "not_installed" ? "openServer" : "openDomain")}
          </Button>
        )
      }
    />
  );
}

function ChooseMain({ domain }: { domain: string }) {
  const t = useTranslations("addresses.mine");
  const [open, setOpen] = useState(false);
  return (
    <Card
      id="addresses-mine"
      title={t("title")}
      intro={t("chooseIntro", { domain })}
      actions={
        <Button size="xs" leftSection={<IconAt size={14} />} onClick={() => setOpen(true)}>
          {t("choose")}
        </Button>
      }
    >
      <FormModal opened={open} onClose={() => setOpen(false)} title={t("choose")} size="md">
        <NewAddress kind="main" domain={domain} onDone={() => setOpen(false)} />
      </FormModal>
    </Card>
  );
}

/** The form of a new address: its name for the main one and aliases, how long for a temporary one. */
function NewAddress({
  kind,
  domain,
  onDone,
}: {
  kind: OwnAddress["kind"];
  domain: string;
  onDone: () => void;
}) {
  const t = useTranslations("addresses.mine");
  const tc = useTranslations();
  const notify = useNotify();
  const create = useCreateAddress();
  const [local, setLocal] = useState("");
  const [note, setNote] = useState("");
  const [hours, setHours] = useState<string>("24");
  const errs = fieldErrors(create.error, tc);
  const named = kind !== "temporary";
  const name = local.trim().toLowerCase();
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate(
          {
            kind,
            local_part: named ? name : null,
            note: note.trim() || null,
            hours: named ? null : Number(hours),
          },
          {
            onSuccess: (a) => {
              notify.saved(t("created", { address: a.address }));
              onDone();
            },
          },
        );
      }}
    >
      <p className="m-0 text-sm">{t(`${kind}Intro`)}</p>
      {named ? (
        <TextInput
          label={t("localPart")}
          description={name ? t("preview", { address: `${name}@${domain}` }) : t("localPartHelp")}
          value={local}
          onChange={(e) => setLocal(e.currentTarget.value)}
          error={errs.local_part}
          autoComplete="off"
          maxLength={64}
          data-autofocus
          required
        />
      ) : (
        <Select
          label={t("lifetime")}
          description={t("lifetimeHelp")}
          data={LIFETIMES.map((h) => ({ value: String(h), label: t(`lifetimes.${h}`) }))}
          value={hours}
          onChange={(v) => setHours(v ?? "24")}
          error={errs.hours}
          allowDeselect={false}
        />
      )}
      {kind !== "main" && (
        <TextInput
          label={t("note")}
          description={t("noteHelp")}
          value={note}
          onChange={(e) => setNote(e.currentTarget.value)}
          maxLength={80}
        />
      )}
      {errs.kind && <Alert color="red">{errs.kind}</Alert>}
      {create.isError && !Object.keys(errs).length && (
        <Alert color="red">{errorMessage(create.error, tc)}</Alert>
      )}
      <FormActions onCancel={onDone}>
        <SubmitButton loading={create.isPending} disabled={named && !name}>
          {t(`create.${kind}`)}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function Addresses({ mine, domain }: { mine: OwnAddresses; domain: string }) {
  const t = useTranslations("addresses.mine");
  const format = useFormatter();
  const [adding, setAdding] = useState<"alias" | "temporary" | null>(null);
  const [removing, setRemoving] = useState<OwnAddress | null>(null);
  const aliases = mine.addresses.filter((a) => a.kind === "alias").length;
  const temporary = mine.addresses.filter((a) => a.kind === "temporary").length;
  const fullAliases = aliases >= mine.max_aliases;
  const fullTemporary = temporary >= mine.max_temporary;
  const others = mine.addresses.length > 1;
  return (
    <Card
      id="addresses-mine"
      title={t("title")}
      intro={t("intro", { domain })}
      actions={
        <>
          <DisabledReason reason={fullAliases ? t("tooManyAliases", { max: mine.max_aliases }) : null}>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconPlus size={14} />}
              disabled={fullAliases}
              onClick={() => setAdding("alias")}
            >
              {t("addAlias")}
            </Button>
          </DisabledReason>
          <DisabledReason reason={fullTemporary ? t("tooManyTemporary", { max: mine.max_temporary }) : null}>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconClockHour4 size={14} />}
              disabled={fullTemporary}
              onClick={() => setAdding("temporary")}
            >
              {t("addTemporary")}
            </Button>
          </DisabledReason>
        </>
      }
    >
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("list")}>
        {mine.addresses.map((a) => {
          const locked = a.kind === "main" && others;
          return (
            <li
              key={a.id}
              data-testid={`address-${a.kind}`}
              className="flex items-center justify-between gap-2 rounded-xl border border-line bg-surface px-3 py-2"
            >
              <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                <div className="flex min-w-0 flex-wrap items-center gap-2">
                  <span className="font-mono text-sm break-all">{a.address}</span>
                  <Copy value={a.address} />
                  <InfoBadge
                    size="sm"
                    variant="light"
                    color={a.kind === "main" ? "accent" : a.kind === "alias" ? "gray" : "yellow"}
                    info={t(`kinds.${a.kind}Info`)}
                  >
                    {t(`kinds.${a.kind}`)}
                  </InfoBadge>
                </div>
                {(a.note || a.expires_at) && (
                  <span className="text-xs text-muted">
                    {[
                      a.note,
                      a.expires_at &&
                        t("until", {
                          when: format.dateTime(new Date(a.expires_at), {
                            dateStyle: "medium",
                            timeStyle: "short",
                          }),
                        }),
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </span>
                )}
              </div>
              <DisabledReason reason={locked ? t("mainLast") : null}>
                <ActionIcon
                  variant="subtle"
                  color="red"
                  disabled={locked}
                  onClick={() => setRemoving(a)}
                  aria-label={t("remove", { address: a.address })}
                >
                  <IconTrash size={16} />
                </ActionIcon>
              </DisabledReason>
            </li>
          );
        })}
      </ul>
      <FormModal
        opened={adding !== null}
        onClose={() => setAdding(null)}
        title={adding === "temporary" ? t("addTemporary") : t("addAlias")}
        size="md"
      >
        {adding && <NewAddress kind={adding} domain={domain} onDone={() => setAdding(null)} />}
      </FormModal>
      <FormModal
        opened={removing !== null}
        onClose={() => setRemoving(null)}
        title={t("removeTitle")}
        size="md"
      >
        {removing && <RemoveAddress address={removing} onDone={() => setRemoving(null)} />}
      </FormModal>
    </Card>
  );
}

function RemoveAddress({ address, onDone }: { address: OwnAddress; onDone: () => void }) {
  const t = useTranslations("addresses.mine");
  const notify = useNotify();
  const remove = useRemoveAddress();
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        remove.mutate(address.id, {
          onSuccess: () => {
            notify.saved(t("removed", { address: address.address }));
            onDone();
          },
          onError: notify.error,
        });
      }}
    >
      <p className="m-0 text-sm">{t("removeConfirm", { address: address.address })}</p>
      <FormActions onCancel={onDone}>
        <SubmitButton color="red" loading={remove.isPending}>
          {t("removeButton")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function Inbox({ addresses }: { addresses: OwnAddress[] }) {
  const t = useTranslations("addresses.inbox");
  const tc = useTranslations();
  const format = useFormatter();
  const [page, setPage] = useState(1);
  const [reading, setReading] = useState<string | null>(null);
  const [writing, setWriting] = useState(false);
  const list = useMyMessages(page, true);
  return (
    <Card
      id="addresses-inbox"
      title={t("title")}
      intro={t("intro")}
      actions={
        <Button size="xs" leftSection={<IconPencil size={14} />} onClick={() => setWriting(true)}>
          {t("write")}
        </Button>
      }
    >
      {list.isPending ? (
        <ListSkeleton />
      ) : list.isError ? (
        <Alert color="red">{errorMessage(list.error, tc)}</Alert>
      ) : list.data.messages.length === 0 ? (
        <Empty>{t("empty")}</Empty>
      ) : (
        <>
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("list")}>
            {list.data.messages.map((m) => (
              <li key={m.id}>
                <button
                  type="button"
                  onClick={() => setReading(m.id)}
                  className="flex w-full cursor-pointer items-start gap-3 rounded-xl border border-line bg-surface px-3 py-2 text-start"
                >
                  <Direction message={m} />
                  <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span className="flex min-w-0 items-center gap-2">
                      <span className={`truncate text-sm ${m.is_read ? "" : "font-semibold"}`}>
                        {m.direction === "outbound"
                          ? t("toList", { to: m.to.join(", ") })
                          : m.from_name || m.from || t("unknownSender")}
                      </span>
                      {m.has_attachments && (
                        <IconPaperclip
                          size={14}
                          className="shrink-0 text-muted"
                          aria-label={t("attachments")}
                        />
                      )}
                      <span className="ms-auto shrink-0 text-xs text-muted">
                        {format.dateTime(new Date(m.at), { dateStyle: "short", timeStyle: "short" })}
                      </span>
                    </span>
                    <span className="truncate text-xs">{m.subject || t("noSubject")}</span>
                    {m.snippet && <span className="truncate text-xs text-muted">{m.snippet}</span>}
                  </span>
                </button>
              </li>
            ))}
          </ul>
          {list.data.pages > 1 && (
            <Pagination
              size="sm"
              total={list.data.pages}
              value={page}
              onChange={setPage}
              getControlProps={(control) => ({ "aria-label": t(`pages.${control}`) })}
            />
          )}
        </>
      )}
      <FormModal opened={reading !== null} onClose={() => setReading(null)} title={t("message")} size="lg">
        {reading && <Message id={reading} />}
      </FormModal>
      <FormModal opened={writing} onClose={() => setWriting(false)} title={t("write")} size="lg">
        <Write addresses={addresses} onDone={() => setWriting(false)} />
      </FormModal>
    </Card>
  );
}

function Direction({ message }: { message: OwnMessage }) {
  const t = useTranslations("addresses.inbox");
  const out = message.direction === "outbound";
  const Icon = out ? IconArrowUpRight : IconArrowDownLeft;
  return (
    <Tooltip label={t(out ? "sent" : "received")}>
      <span className="mt-0.5 shrink-0 text-muted" role="img" aria-label={t(out ? "sent" : "received")}>
        <Icon size={16} />
      </span>
    </Tooltip>
  );
}

/** A message as it came: its text only, shown as text (never as HTML). */
function Message({ id }: { id: string }) {
  const t = useTranslations("addresses.inbox");
  const tc = useTranslations();
  const format = useFormatter();
  const m = useMyMessage(id);
  if (m.isPending) return <ListSkeleton rows={2} />;
  if (m.isError) return <Alert color="red">{errorMessage(m.error, tc)}</Alert>;
  const d = m.data;
  return (
    <div className="flex flex-col gap-3">
      <h4 className="m-0 text-base font-semibold break-words">{d.subject || t("noSubject")}</h4>
      <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
        <dt className="text-muted">{t("from")}</dt>
        <dd className="m-0 break-all">{d.from_name ? `${d.from_name} <${d.from ?? ""}>` : (d.from ?? "")}</dd>
        {d.to.length > 0 && (
          <>
            <dt className="text-muted">{t("to")}</dt>
            <dd className="m-0 break-all">{d.to.join(", ")}</dd>
          </>
        )}
        {d.cc.length > 0 && (
          <>
            <dt className="text-muted">{t("cc")}</dt>
            <dd className="m-0 break-all">{d.cc.join(", ")}</dd>
          </>
        )}
        <dt className="text-muted">{t("date")}</dt>
        <dd className="m-0">{format.dateTime(new Date(d.at), { dateStyle: "full", timeStyle: "short" })}</dd>
      </dl>
      <div className="max-h-[50vh] overflow-auto rounded-xl border border-line bg-surface p-3 text-sm whitespace-pre-wrap break-words">
        {d.text || t("noText")}
      </div>
      {d.attachments.length > 0 && (
        <p className="m-0 flex items-start gap-1.5 text-xs text-muted">
          <IconPaperclip size={14} className="mt-0.5 shrink-0" aria-hidden="true" />
          {t("attachmentsList", { names: d.attachments.join(", ") })}
        </p>
      )}
    </div>
  );
}

function Write({ addresses, onDone }: { addresses: OwnAddress[]; onDone: () => void }) {
  const t = useTranslations("addresses.inbox");
  const tc = useTranslations();
  const notify = useNotify();
  const send = useSendFromAddress();
  // One key for this form: clicking again, or a retry after a lost answer, sends nothing twice.
  const [key] = useState(newKey);
  const [from, setFrom] = useState(addresses.find((a) => a.kind === "main")?.address ?? "");
  const [to, setTo] = useState("");
  const [subject, setSubject] = useState("");
  const [text, setText] = useState("");
  const errs = fieldErrors(send.error, tc);
  const recipients = to
    .split(/[,;\s]+/)
    .map((s) => s.trim())
    .filter(Boolean);
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        send.mutate(
          { key, from, to: recipients, subject: subject.trim(), text },
          {
            onSuccess: () => {
              notify.saved(t("sentNow"));
              onDone();
            },
          },
        );
      }}
    >
      <Select
        label={t("from")}
        data={addresses.map((a) => ({ value: a.address, label: a.address }))}
        value={from}
        onChange={(v) => setFrom(v ?? from)}
        error={errs.from}
        allowDeselect={false}
      />
      <TextInput
        label={t("to")}
        description={t("toHelp")}
        value={to}
        onChange={(e) => setTo(e.currentTarget.value)}
        error={errs.to}
        type="text"
        inputMode="email"
        autoComplete="off"
        data-autofocus
        required
      />
      <TextInput
        label={t("subject")}
        value={subject}
        onChange={(e) => setSubject(e.currentTarget.value)}
        error={errs.subject}
        maxLength={300}
        required
      />
      <Textarea
        label={t("text")}
        value={text}
        onChange={(e) => setText(e.currentTarget.value)}
        error={errs.text}
        autosize
        minRows={6}
        maxRows={16}
        required
      />
      {send.isError && !Object.keys(errs).length && <Alert color="red">{errorMessage(send.error, tc)}</Alert>}
      <FormActions onCancel={onDone}>
        <SubmitButton
          loading={send.isPending}
          disabled={!recipients.length || !subject.trim() || !text.trim()}
        >
          {t("send")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function Copy({ value }: { value: string }) {
  const t = useTranslations("addresses.mine");
  return (
    <CopyButton value={value}>
      {({ copied, copy }) => (
        <Tooltip label={copied ? t("copied") : t("copy")}>
          <ActionIcon size="sm" variant="subtle" onClick={copy} aria-label={t("copy")}>
            {copied ? <IconCheck size={14} /> : <IconCopy size={14} />}
          </ActionIcon>
        </Tooltip>
      )}
    </CopyButton>
  );
}
