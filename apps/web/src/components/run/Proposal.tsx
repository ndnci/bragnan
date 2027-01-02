"use client";

import { Button, PasswordInput } from "@mantine/core";
import { IconAdjustmentsHorizontal, IconServerCog } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  useAcceptProposal,
  useAskForProposal,
  useDeclineProposal,
  useInstanceSettings,
  useProposal,
  type Proposal,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { Command } from "../Copy";
import { SubmitButton, Explained } from "../Explain";
import { OptionForm } from "../panels/options/OptionForm";
import { useNotify } from "../panels/ui";

/** Setting the assistant proposes, under the answer that says so (ADR-0140). */
export function ProposalReview({
  id,
  onAsk,
  asking,
}: {
  id: string;
  /** Sends the next message of this conversation. */
  onAsk: (text: string) => void;
  asking: boolean;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("proposals");
  const { data: p } = useProposal(id);
  // Others were proposed since: their card says it.
  if (!p || p.status === "replaced") return null;
  if (p.step !== "answered") return <ProposalCard proposal={p} />;
  const accepted = p.status === "accepted";
  const said = !accepted
    ? "declined"
    : p.kind === "part"
      ? "installing"
      : p.kind === "show"
        ? "shown"
        : "accepted";
  return (
    <div
      className="flex flex-wrap items-center gap-2 rounded-2xl border border-line bg-bg px-4 py-3 text-sm"
      data-testid="proposal"
      role="status"
    >
      <span className="min-w-0 flex-1">{t(said, { name: p.name })}</span>
      {accepted && p.kind !== "show" && (
        <Explained info={tips("goOn")}>
          <Button size="compact-sm" variant="light" loading={asking} onClick={() => onAsk(t("goOnMessage"))}>
            {t("goOn")}
          </Button>
        </Explained>
      )}
    </div>
  );
}

/** What it would change, what it is for, and the decision. */
export function ProposalCard({ proposal: p }: { proposal: Proposal }) {
  const t = useTranslations("proposals");
  const to = useTranslations("options");
  const notify = useNotify();
  const openSettings = useUi((s) => s.openSettings);
  const accept = useAcceptProposal();
  const decline = useDeclineProposal();
  const ask = useAskForProposal();
  const errs = fieldErrors(accept.error, useTranslations());
  const [password, setPassword] = useState("");
  const [filling, setFilling] = useState(false);
  const { step } = p;
  const mine = p.kind === "personal" || p.kind === "show";
  // Signed in without a password, too long ago: only a new sign-in proves who it is.
  const signInAgain = p.needs_password && !p.has_password;
  const asks = p.needs_password && p.has_password;
  const busy = accept.isPending || decline.isPending || ask.isPending;
  const Icon = p.kind === "part" ? IconServerCog : IconAdjustmentsHorizontal;
  const value = (v: string | null | undefined, toggle: boolean) =>
    v == null ? t("empty") : toggle ? t(v === "true" ? "on" : "off") : v;
  const does = step === "apply" || step === "password";
  const failed = (e: unknown) => {
    if (!(e instanceof ApiError) || !e.fields.some((f) => f.field === "password")) notify.error(e);
  };
  const info =
    step === "ask"
      ? t("askInfo")
      : step === "wait"
        ? t("waiting")
        : step === "managed"
          ? t("managed")
          : step === "done"
            ? t("already")
            : step === "screen"
              ? t("fillInInfo")
              : step === "command"
                ? t("command")
                : signInAgain
                  ? to("signInAgain")
                  : p.kind === "show"
                    ? t("showInfo")
                    : null;
  return (
    <section
      aria-label={t("title")}
      data-testid="proposal"
      data-decide=""
      className="shrink-0 rounded-2xl border border-accent/40 bg-bg px-4 py-3"
    >
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          accept.mutate({ id: p.id, password: asks ? password : null }, { onError: failed });
        }}
      >
        <div className="flex items-start gap-3">
          <span
            className="grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-surface text-accent"
            aria-hidden="true"
          >
            <Icon size={17} stroke={1.7} />
          </span>
          <div className="min-w-0 flex-1">
            {!p.mine && (
              <span className="block text-[11px] text-muted" dir="auto">
                {t("askedBy", { name: p.user_name })}
              </span>
            )}
            <b className="block text-sm font-medium">{p.name}</b>
            <span className="block text-xs text-muted">
              {t(mine ? "onlyYou" : p.kind === "part" ? "install" : "everyone")}
            </span>
            {p.about && <p className="m-0 mt-1 text-xs text-muted">{p.about}</p>}
            {p.note && (
              <p className="m-0 mt-1 whitespace-pre-wrap text-[13px] [overflow-wrap:anywhere]" dir="auto">
                {p.note}
              </p>
            )}
          </div>
        </div>
        {p.changes.length > 0 && (
          <dl className="m-0 flex flex-col gap-1 rounded-xl border border-line bg-surface px-3 py-2 text-[13px]">
            {p.changes.map((c) => {
              const [before, after] = [value(c.before, c.toggle), value(c.after, c.toggle)];
              // What it is now is not everyone's to know.
              const known = step !== "ask" && step !== "wait";
              return (
                <div key={c.name ?? ""} className="flex flex-wrap items-baseline gap-x-2">
                  {c.name && <dt className="text-muted">{c.name}</dt>}
                  <dd className="m-0 [overflow-wrap:anywhere]">
                    {known && (
                      <>
                        <span className="sr-only">{t("change", { before, after })}</span>
                        <span aria-hidden="true" className="text-muted">
                          {before} →{" "}
                        </span>
                      </>
                    )}
                    <b className="font-semibold" aria-hidden={known}>
                      {after}
                    </b>
                  </dd>
                </div>
              );
            })}
          </dl>
        )}
        {p.outside && step !== "wait" && <p className="m-0 text-xs text-muted">{t("outside")}</p>}
        {info && <p className="m-0 text-xs text-muted">{info}</p>}
        {step === "command" && p.command && <Command>{p.command}</Command>}
        {asks && does && (
          <PasswordInput
            label={to("password")}
            description={to("passwordWhy")}
            autoComplete="current-password"
            required
            value={password}
            error={errs.password}
            onChange={(e) => setPassword(e.currentTarget.value)}
          />
        )}
        <div className="flex flex-wrap items-center gap-2">
          {does && !signInAgain && (
            <SubmitButton
              size="compact-sm"
              loading={accept.isPending}
              disabled={(busy && !accept.isPending) || (asks && !password)}
            >
              {t(p.kind === "part" ? "acceptInstall" : p.kind === "show" ? "show" : "accept")}
            </SubmitButton>
          )}
          {step === "done" && !p.mine && (
            <Button type="submit" size="compact-sm" loading={accept.isPending}>
              {t("tell")}
            </Button>
          )}
          {step === "screen" && (
            <Button size="compact-sm" onClick={() => setFilling(true)}>
              {t("fillIn")}
            </Button>
          )}
          {(step === "open" || step === "command") && (
            <Button size="compact-sm" variant="light" onClick={() => openSettings(p.section)}>
              {t("open")}
            </Button>
          )}
          {step === "ask" && (
            <Button
              size="compact-sm"
              loading={ask.isPending}
              disabled={busy && !ask.isPending}
              onClick={() => ask.mutate(p.id, { onError: notify.error })}
            >
              {t("ask")}
            </Button>
          )}
          {step !== "wait" && (
            <Button
              size="compact-sm"
              variant="default"
              loading={decline.isPending}
              disabled={busy && !decline.isPending}
              onClick={() => decline.mutate(p.id, { onError: notify.error })}
            >
              {t(p.mine ? "decline" : "refuse")}
            </Button>
          )}
        </div>
      </form>
      {filling && <FilledForm proposal={p} onClose={() => setFilling(false)} />}
    </section>
  );
}

/** The form of the setting, with what is proposed filled in: saving it answers. */
function FilledForm({ proposal: p, onClose }: { proposal: Proposal; onClose: () => void }) {
  const settings = useInstanceSettings().data;
  const setting = settings?.groups.flatMap((g) => g.settings).find((s) => s.id === p.target);
  return <OptionForm setting={setting ?? null} proposed={p.wanted} onClose={onClose} />;
}
