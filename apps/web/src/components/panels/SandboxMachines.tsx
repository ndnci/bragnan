"use client";

import type { Schemas } from "@bragnan/sdk";
import { ActionIcon, Button, PasswordInput, Textarea, TextInput, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconPlus, IconServer2, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { type FormEvent, type ReactNode, useState } from "react";
import { useCan } from "@/lib/access";
import { useAddSandboxMachine, useRemoveSandboxMachine, useSandboxMachines } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { GuideLink, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { ImagePull } from "./ImagePull";
import { Card, Empty, useNotify } from "./ui";

type Machines = Schemas["SandboxMachines"];
type Machine = Schemas["SandboxMachine"];

const COLORS = { ready: "green", off: "yellow", unreachable: "red", refused: "red" } as const;

/**
 * Administration → Instance (ADR-0209): the other machines where programs and browsers run, each added by the code
 * that it made.
 */
export function SandboxMachines() {
  const t = useTranslations("settings.sandbox.machines");
  const to = useTranslations("options.errors");
  const mayChange = useCan("server");
  const list = useSandboxMachines().data;
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<Machine | null>(null);
  // A host that keeps this to itself has nothing to say about it.
  if (!list || (list.locked === "by_host" && list.machines.length === 0)) return null;
  const full = list.machines.length >= list.most;
  const change = mayChange && !list.locked;
  return (
    <Card
      id="sandbox-machines"
      title={t("title")}
      intro={t("intro")}
      actions={<GuideLink page="docs/operations/sandbox-machines" />}
    >
      {list.locked && (
        <Alert color="gray" variant="light">
          {to(list.locked === "by_host" ? "by_host" : "managed")}
        </Alert>
      )}
      {list.machines.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {list.machines.map((m) => (
            <Row key={m.name} machine={m} onRemove={change ? () => setRemoving(m) : undefined} />
          ))}
        </ul>
      )}
      {list.machines.length > 0 && (
        <p className="m-0 text-xs text-muted">{t(list.here ? "thenHere" : "onlyThere")}</p>
      )}
      {change && (
        <div className="flex flex-wrap items-center gap-2">
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            data-reason-shown
            disabled={full}
            onClick={() => setAdding(true)}
          >
            {t("add")}
          </Button>
          {full && <span className="text-xs text-muted">{t("full", { count: list.most })}</span>}
        </div>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("add")}>
        {adding && <Add list={list} onDone={() => setAdding(false)} />}
      </FormModal>
      <FormModal
        opened={removing !== null}
        onClose={() => setRemoving(null)}
        title={t("removeTitle", { name: removing?.name ?? "" })}
      >
        {removing && <Remove list={list} machine={removing} onDone={() => setRemoving(null)} />}
      </FormModal>
    </Card>
  );
}

function Row({ machine: m, onRemove }: { machine: Machine; onRemove?: () => void }) {
  const t = useTranslations("settings.sandbox");
  const image = m.browser_image?.state;
  const about = [
    m.address,
    m.isolation && t(m.isolation === "gvisor" ? "gvisor" : "container"),
    m.state === "ready" && m.free_places != null && t("machines.places", { count: m.free_places }),
  ].filter(Boolean);
  return (
    <li className="flex flex-col gap-1 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="flex items-start justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2">
          <IconServer2 size={18} aria-hidden="true" className="shrink-0 text-muted" />
          <span className="min-w-0 text-sm font-medium [overflow-wrap:anywhere]">{m.name}</span>
        </div>
        <span className="flex shrink-0 flex-wrap items-center justify-end gap-1">
          {m.main && (
            <InfoBadge info={t("machines.mainInfo")} size="sm" variant="light" color="gray">
              {t("machines.main")}
            </InfoBadge>
          )}
          <InfoBadge info={t(`machines.about.${m.state}`)} size="sm" variant="light" color={COLORS[m.state]}>
            {t(`machines.states.${m.state}`)}
          </InfoBadge>
        </span>
      </div>
      <div className="flex items-end justify-between gap-2">
        <div className="min-w-0 text-xs text-muted">
          <p className="m-0 [overflow-wrap:anywhere]">{about.join(" · ")}</p>
          {image === "downloading" && (
            <ImagePull pull={m.browser_image?.pull}>{t("browser.downloading")}</ImagePull>
          )}
          {image === "failed" && <p className="m-0">{t("machines.noBrowser")}</p>}
        </div>
        {onRemove && (
          <Tooltip label={t("machines.remove", { name: m.name })}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={t("machines.remove", { name: m.name })}
              onClick={onRemove}
            >
              <IconTrash size={16} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        )}
      </div>
      {(m.state === "unreachable" || m.state === "refused") && (
        <Alert color={COLORS[m.state]} variant="light" p="xs">
          {t(`machines.about.${m.state}`)}
        </Alert>
      )}
    </li>
  );
}

/** Asks for the password when the sign-in is not recent; without one, only a new sign-in proves who it is. */
function Confirmed({
  list,
  error,
  pending,
  ready = true,
  label,
  danger = false,
  onCancel,
  onSubmit,
  children,
}: {
  list: Machines;
  error: Error | null;
  pending: boolean;
  ready?: boolean;
  label: string;
  danger?: boolean;
  onCancel: () => void;
  onSubmit: (password: string | null) => void;
  children: ReactNode;
}) {
  const to = useTranslations("options");
  const tc = useTranslations();
  const [password, setPassword] = useState("");
  const asks = list.needs_password && list.has_password;
  const errs = fieldErrors(error, tc);
  if (list.needs_password && !list.has_password)
    return (
      <div className="flex flex-col gap-4">
        <p className="m-0 text-sm">{to("signInAgain")}</p>
        <FormActions onCancel={onCancel}>{null}</FormActions>
      </div>
    );
  const submit = (e: FormEvent) => {
    e.preventDefault();
    onSubmit(asks ? password : null);
  };
  return (
    <form className="flex flex-col gap-4" onSubmit={submit} aria-label={label}>
      {children}
      {asks && (
        <PasswordInput
          label={to("password")}
          autoComplete="current-password"
          required
          value={password}
          error={errs.password}
          onChange={(e) => setPassword(e.currentTarget.value)}
        />
      )}
      {error && Object.keys(errs).length === 0 && (
        <Alert color="red" variant="light">
          {errorMessage(error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onCancel}>
        <SubmitButton
          color={danger ? "red" : undefined}
          disabled={!ready || (asks && !password)}
          loading={pending}
        >
          {label}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function Add({ list, onDone }: { list: Machines; onDone: () => void }) {
  const t = useTranslations("settings.sandbox.machines");
  const tc = useTranslations();
  const add = useAddSandboxMachine();
  const notify = useNotify();
  const [code, setCode] = useState("");
  const [name, setName] = useState("");
  const errs = fieldErrors(add.error, tc);
  return (
    <Confirmed
      list={list}
      error={add.error}
      pending={add.isPending}
      ready={code.trim() !== ""}
      label={t("add")}
      onCancel={onDone}
      onSubmit={(password) =>
        add.mutate(
          { code: code.trim(), name: name.trim() || null, password },
          {
            onSuccess: () => {
              notify.saved();
              onDone();
            },
          },
        )
      }
    >
      <ol className="m-0 flex list-decimal flex-col gap-2 ps-5 text-sm">
        {(["machine", "command", "paste"] as const).map((step) => (
          <li key={step}>{t(`steps.${step}`)}</li>
        ))}
      </ol>
      <GuideLink page="docs/operations/sandbox-machines" />
      <Textarea
        data-autofocus
        label={t("code")}
        description={t("codeHelp")}
        required
        autosize
        minRows={3}
        maxRows={6}
        spellCheck={false}
        autoComplete="off"
        value={code}
        error={errs.code}
        onChange={(e) => setCode(e.currentTarget.value)}
      />
      <TextInput
        label={t("name")}
        description={t("nameHelp")}
        maxLength={40}
        value={name}
        error={errs.name}
        onChange={(e) => setName(e.currentTarget.value)}
      />
    </Confirmed>
  );
}

function Remove({ list, machine, onDone }: { list: Machines; machine: Machine; onDone: () => void }) {
  const t = useTranslations("settings.sandbox.machines");
  const remove = useRemoveSandboxMachine();
  const notify = useNotify();
  return (
    <Confirmed
      list={list}
      error={remove.error}
      pending={remove.isPending}
      label={t("removeConfirm")}
      danger
      onCancel={onDone}
      onSubmit={(password) =>
        remove.mutate(
          { name: machine.name, password },
          {
            onSuccess: () => {
              notify.saved();
              onDone();
            },
          },
        )
      }
    >
      <p className="m-0 text-sm">{t("removeAsk")}</p>
    </Confirmed>
  );
}
