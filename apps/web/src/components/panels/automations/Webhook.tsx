"use client";

import { Button, CopyButton, PasswordInput, Textarea } from "@mantine/core";
import {
  IconBrandGithub,
  IconBrandStripe,
  IconCheck,
  IconCopy,
  IconKey,
  IconLink,
  IconPlayerPlay,
  IconTerminal2,
  IconWebhook,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { type ReactNode, useState } from "react";
import { Alert } from "@/components/Alert";
import { confirmAction } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import {
  useRotateWebhookSecret,
  useTestWebhook,
  useWebhookCalls,
  type Automation,
  type WebhookCall,
  type WebhookScheme,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { DisabledReason, Explained, GuideLink, InfoBadge } from "../../Explain";
import { Select } from "../../Select";
import { ListSkeleton, useNotify } from "../ui";

/** Who may call, the best known services first; each proves itself in its own way (ADR-0264). */
const SCHEMES: { value: WebhookScheme; icon: ReactNode }[] = [
  { value: "github", icon: <IconBrandGithub size={16} aria-hidden="true" /> },
  { value: "stripe", icon: <IconBrandStripe size={16} aria-hidden="true" /> },
  { value: "standard", icon: <IconWebhook size={16} aria-hidden="true" /> },
  { value: "address", icon: <IconLink size={16} aria-hidden="true" /> },
  { value: "bragnan", icon: <IconTerminal2 size={16} aria-hidden="true" /> },
];
/** These make the secret themselves, once they have the address. */
const THEIRS: WebhookScheme[] = ["stripe", "standard"];

const COLORS: Record<WebhookCall["outcome"], string> = {
  started: "green",
  ping: "green",
  test: "blue",
  repeated: "gray",
  unsigned: "red",
  signature: "red",
  late: "red",
  too_large: "red",
  too_many: "yellow",
  paused: "yellow",
};
const FINE: WebhookCall["outcome"][] = ["started", "ping", "test"];

/** Which service starts the automation: how it proves itself, its address, a try, and what arrived lately. */
export function Webhook({ automation: a }: { automation: Automation }) {
  const t = useTranslations("automations.webhook");
  const tips = useTranslations("tips");
  const tc = useTranslations();
  const notify = useNotify();
  const calls = useWebhookCalls(a.id);
  const rotate = useRotateWebhookSecret();
  const set = a.webhook_scheme ?? null;
  const [picked, setPicked] = useState<WebhookScheme | null>(set);
  const [given, setGiven] = useState("");
  const [made, setMade] = useState<{ secret?: string | null; url: string } | null>(null);
  const theirs = picked !== null && THEIRS.includes(picked);
  const errors = fieldErrors(rotate.error, tc);

  const save = async () => {
    if (!picked) return;
    if (set && !(await confirmAction({ message: t("rotateConfirm"), confirmLabel: t("rotate") }))) return;
    rotate.mutate(
      { id: a.id, scheme: picked, secret: theirs ? given : undefined },
      {
        onSuccess: (r) => {
          setGiven("");
          setMade(theirs ? null : r);
          if (theirs) notify.saved(t("saved"));
        },
        onError: notify.error,
      },
    );
  };

  return (
    <section
      className="flex flex-col gap-3 border-t border-line pt-4"
      aria-labelledby="automation-webhook-title"
    >
      <div className="flex flex-col items-start gap-2">
        <h4 id="automation-webhook-title" className="m-0 text-sm font-semibold">
          {t("title")}
        </h4>
        <p className="m-0 text-xs text-muted">{t("help")}</p>
        <GuideLink page="docs/guide/webhooks" />
      </div>
      <Select
        size="xs"
        className="sm:max-w-md"
        label={t("who")}
        placeholder={t("whoPlaceholder")}
        allowDeselect={false}
        value={picked}
        onChange={(v) => {
          setPicked(v as WebhookScheme | null);
          setMade(null);
          rotate.reset();
        }}
        data={SCHEMES.map(({ value, icon }) => ({
          value,
          icon,
          label: t(`schemes.${value}`),
          hint: t(`schemesHint.${value}`),
        }))}
      />
      {!set && <Notice tone="warn">{t("noSecret")}</Notice>}
      {picked && (
        <>
          {picked === "address" && <Notice tone="warn">{t("addressLessSafe")}</Notice>}
          <p className="m-0 text-xs">{t(`steps.${picked}`)}</p>
          {picked !== "address" && calls.data && <Field label={t("url")} value={calls.data.url} />}
          <div className="flex flex-wrap items-end gap-2">
            {theirs && (
              <PasswordInput
                size="xs"
                className="w-full min-w-0 sm:w-auto sm:max-w-md sm:flex-1"
                label={t("given")}
                placeholder="whsec_…"
                autoComplete="off"
                value={given}
                error={errors.secret && t("givenWrong")}
                onChange={(e) => setGiven(e.currentTarget.value)}
              />
            )}
            <DisabledReason
              reason={theirs && !given.trim() ? tc("common.fillRequired") : null}
              info={tips(theirs ? "secret.save" : set ? "secret.rotate" : "secret.create")}
            >
              <Button
                size="xs"
                variant={set === picked ? "default" : "filled"}
                leftSection={<IconKey size={14} aria-hidden="true" />}
                loading={rotate.isPending}
                disabled={theirs && !given.trim()}
                onClick={() => void save()}
              >
                {theirs
                  ? t("save")
                  : picked === "address"
                    ? t(set ? "newAddress" : "createAddress")
                    : t(set ? "rotate" : "create")}
              </Button>
            </DisabledReason>
          </div>
        </>
      )}
      {made && (
        <Alert color="yellow" variant="light" title={t("shownOnce")}>
          <div className="flex flex-col gap-2 text-xs">
            <Field label={t("url")} value={made.url} />
            {made.secret && <Field label={t("secret")} value={made.secret} />}
            {picked === "bragnan" && <p className="m-0">{t("howTo")}</p>}
          </div>
        </Alert>
      )}
      {set && <Calls automation={a} />}
    </section>
  );
}

/** A try, and the last calls: accepted or refused, and what to do about it. */
function Calls({ automation: a }: { automation: Automation }) {
  const t = useTranslations("automations.webhook");
  const tips = useTranslations("tips");
  const format = useFormatter();
  const notify = useNotify();
  const calls = useWebhookCalls(a.id);
  const test = useTestWebhook(a.id);
  const [body, setBody] = useState("");
  return (
    <>
      <div className="flex flex-wrap items-end gap-2">
        <Textarea
          size="xs"
          className="min-w-0 flex-1 sm:max-w-md"
          label={t("tryBody")}
          placeholder={'{"type": "order.paid", "amount": 42}'}
          autosize
          minRows={1}
          maxRows={8}
          value={body}
          onChange={(e) => setBody(e.currentTarget.value)}
        />
        <Explained info={tips("tryWebhook")}>
          <Button
            size="xs"
            variant="default"
            leftSection={<IconPlayerPlay size={14} aria-hidden="true" />}
            loading={test.isPending}
            onClick={() =>
              test.mutate(body, { onSuccess: () => notify.saved(t("tried")), onError: notify.error })
            }
          >
            {t("try")}
          </Button>
        </Explained>
      </div>
      <h5 className="m-0 text-xs font-semibold">{t("calls")}</h5>
      {!calls.data ? (
        <ListSkeleton />
      ) : calls.data.calls.length === 0 ? (
        <p className="m-0 text-xs text-muted">{t("noCalls")}</p>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("calls")}>
          {calls.data.calls.map((c) => (
            <li
              key={c.id}
              className="flex flex-col gap-1 rounded-xl border border-line bg-surface px-3 py-2 text-xs"
            >
              <div className="flex items-start justify-between gap-2">
                <span className="flex min-w-0 flex-wrap gap-x-2">
                  <b className="font-medium">
                    {format.dateTime(new Date(c.received_at), { dateStyle: "medium", timeStyle: "medium" })}
                  </b>
                  {c.event && <code className="break-all text-muted">{c.event}</code>}
                </span>
                <InfoBadge
                  info={t(`outcomesInfo.${c.outcome}`)}
                  size="xs"
                  className="shrink-0"
                  variant="light"
                  color={COLORS[c.outcome]}
                >
                  {t(`outcomes.${c.outcome}`)}
                </InfoBadge>
              </div>
              {!FINE.includes(c.outcome) && (
                <span className="text-muted">{t(`outcomesInfo.${c.outcome}`)}</span>
              )}
              {c.host && <span className="text-muted">{t("otherHost", { host: c.host })}</span>}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

function Field({ label, value }: { label: string; value: string }) {
  const t = useTranslations("automations.webhook");
  return (
    <div className="flex flex-wrap items-center gap-2 text-xs sm:flex-nowrap">
      <span className="w-full shrink-0 font-semibold sm:w-16">{label}</span>
      <code className="min-w-0 flex-1 break-all rounded-md bg-surface px-2 py-1">{value}</code>
      <CopyButton value={value}>
        {({ copied, copy }) => (
          <Button
            size="compact-xs"
            variant="default"
            aria-label={t("copy", { what: label })}
            leftSection={copied ? <IconCheck size={12} /> : <IconCopy size={12} />}
            onClick={copy}
          >
            {copied ? t("copied") : t("copyShort")}
          </Button>
        )}
      </CopyButton>
    </div>
  );
}
