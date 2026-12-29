"use client";

import { Button, TextInput } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconExternalLink } from "@tabler/icons-react";
import type { Schemas } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useEffect, useState, type ReactNode } from "react";
import { create } from "zustand";
import {
  useFinishOpenRouter,
  useProviders,
  useStartChatgptSignIn,
  useStartOpenRouter,
  useSubscriptions,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { chatgptAccounts, readReturn, returnMessageKey } from "@/lib/subscriptions";
import { BrandLogo } from "../BrandLogo";
import { DisabledReason, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { useNotify } from "./ui";

/** Where a Claude API key is made: the path Anthropic allows for apps such as Bragnan. */
export const CLAUDE_KEYS_URL = "https://console.anthropic.com/settings/keys";

/** Sends this tab to a sign-in page; it comes back to `#models=…`. */
function go(url: string) {
  window.location.assign(url);
}

/**
 * "Use a subscription you already have" (ADR-0070): a ChatGPT plan through OpenAI's sign-in for
 * open-source apps, OpenRouter in one click, and why a Claude plan cannot be used.
 */
export function Subscriptions() {
  const t = useTranslations("settings.models.subs");
  const subs = useSubscriptions();
  if (!subs.data) return <PlanWelcome />;
  return (
    <section className="flex flex-col gap-2" aria-labelledby="subscriptions-title">
      <h3 id="subscriptions-title" className="m-0 text-sm font-semibold">
        {t("title")}
      </h3>
      <p className="m-0 text-sm text-muted">{t("intro")}</p>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        <ChatgptRow info={subs.data.chatgpt} />
        <OpenRouterRow info={subs.data.openrouter} />
        <Row
          icon={<BrandLogo brand="claude" />}
          name={t("claude.name")}
          badge={
            <InfoBadge info={t("claude.info")} variant="outline" color="gray">
              {t("claude.badge")}
            </InfoBadge>
          }
          what={t("claude.what")}
          action={
            <Button
              component="a"
              href={CLAUDE_KEYS_URL}
              target="_blank"
              rel="noopener noreferrer"
              size="xs"
              variant="default"
              rightSection={<IconExternalLink size={12} aria-hidden="true" />}
            >
              {t("claude.getKey")}
            </Button>
          }
        />
      </ul>
      <PlanWelcome />
    </section>
  );
}

function Row({
  icon,
  name,
  badge,
  what,
  next,
  note,
  action,
}: {
  icon: ReactNode;
  name: string;
  badge?: ReactNode;
  what: string;
  /** What happens after the click. */
  next?: string;
  /** What the service is told, and where to change it. */
  note?: string;
  action: ReactNode;
}) {
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line px-4 py-3">
      <div className="min-w-0 flex-1 basis-64">
        <div className="flex flex-wrap items-center gap-2">
          {icon}
          <span className="text-sm font-semibold">{name}</span>
          {badge}
        </div>
        <p className="m-0 mt-1 text-xs text-muted">{what}</p>
        {next && <p className="m-0 mt-1 text-xs text-muted">{next}</p>}
        {note && <p className="m-0 mt-1 text-xs text-muted">{note}</p>}
      </div>
      <div className="flex flex-wrap items-center gap-2">{action}</div>
    </li>
  );
}

function ChatgptRow({ info }: { info: Schemas["ChatgptPlanInfo"] }) {
  const t = useTranslations("settings.models.subs");
  const start = useStartChatgptSignIn();
  const providers = useProviders();
  const notify = useNotify();
  const { connected, saved } = chatgptAccounts(info.accounts);
  const reason = info.unavailable ? t(`chatgpt.unavailable.${info.unavailable}`) : null;
  const signIn = (account: string | null) =>
    start.mutate(account, { onSuccess: (r) => go(r.url), onError: notify.error });
  const hasProvider = (providers.data ?? []).some((p) => p.kind === "chatgpt");
  return (
    <Row
      icon={<BrandLogo brand="openai" />}
      name={t("chatgpt.name")}
      what={t("chatgpt.what")}
      next={
        connected && hasProvider ? t("chatgpt.signedIn", { email: connected.email ?? "" }) : t("chatgpt.next")
      }
      action={
        connected && hasProvider ? null : (
          <>
            <DisabledReason reason={reason}>
              <Button
                size="xs"
                color="dark"
                data-oai-siwc-button
                leftSection={<BrandLogo brand="openai" size={14} />}
                disabled={Boolean(reason)}
                loading={start.isPending}
                onClick={() => signIn(saved?.id ?? null)}
              >
                {saved?.email ? t("chatgpt.again", { email: saved.email }) : t("chatgpt.button")}
              </Button>
            </DisabledReason>
            {saved && !reason && (
              <Button size="xs" variant="subtle" disabled={start.isPending} onClick={() => signIn(null)}>
                {t("chatgpt.another")}
              </Button>
            )}
          </>
        )
      }
      badge={
        info.unavailable === "loopback_only" ? (
          <InfoBadge info={reason} variant="outline" color="gray">
            {t("chatgpt.thisComputer")}
          </InfoBadge>
        ) : undefined
      }
    />
  );
}

function OpenRouterRow({ info }: { info: Schemas["OpenRouterConnectInfo"] }) {
  const named = useTranslations("namesApp");
  const t = useTranslations("settings.models.subs");
  const start = useStartOpenRouter();
  const notify = useNotify();
  const [paste, setPaste] = useState<{ url: string; state: string } | null>(null);
  const reason = info.unavailable ? t("devVmOnly") : null;
  return (
    <Row
      icon={<BrandLogo brand="openrouter" />}
      name={t("openrouter.name")}
      what={t("openrouter.what")}
      next={info.back === "paste" ? t("openrouter.nextPaste") : t("openrouter.next")}
      note={named("connect")}
      action={
        <>
          <DisabledReason reason={reason}>
            <Button
              size="xs"
              variant="default"
              disabled={Boolean(reason)}
              loading={start.isPending}
              onClick={() =>
                start.mutate(
                  {},
                  {
                    onSuccess: (r) => {
                      if (r.back === "paste" && r.state) setPaste({ url: r.url, state: r.state });
                      else go(r.url);
                    },
                    onError: notify.error,
                  },
                )
              }
            >
              {t("openrouter.button")}
            </Button>
          </DisabledReason>
          <FormModal
            opened={Boolean(paste)}
            onClose={() => setPaste(null)}
            title={t("openrouter.button")}
            size="md"
          >
            {paste && <PasteCode {...paste} onDone={() => setPaste(null)} />}
          </FormModal>
        </>
      }
    />
  );
}

/** For an instance at a local-network address: OpenRouter shows a code, pasted here. */
function PasteCode({ url, state, onDone }: { url: string; state: string; onDone: () => void }) {
  const t = useTranslations("settings.models.subs.openrouter");
  const tAll = useTranslations();
  const finish = useFinishOpenRouter();
  const notify = useNotify();
  const [code, setCode] = useState("");
  const errors = fieldErrors(finish.error, tAll);
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("button")}
      onSubmit={(e) => {
        e.preventDefault();
        finish.mutate(
          { state, code: code.trim() },
          {
            onSuccess: () => {
              notify.saved(t("connected"));
              onDone();
            },
          },
        );
      }}
    >
      <p className="m-0 text-sm text-muted">{t("pasteIntro")}</p>
      <div>
        <Button
          component="a"
          href={url}
          target="_blank"
          rel="noopener noreferrer"
          size="xs"
          variant="default"
          rightSection={<IconExternalLink size={12} aria-hidden="true" />}
        >
          {t("open")}
        </Button>
      </div>
      <TextInput
        label={t("code")}
        required
        autoComplete="off"
        value={code}
        onChange={(e) => setCode(e.currentTarget.value)}
        error={errors.code}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!code.trim()} reason={t("codeFirst")} loading={finish.isPending}>
          {t("finish")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Whether the first-time note about using a ChatGPT plan is open. */
const useWelcome = create<{ open: boolean }>(() => ({ open: false }));

/**
 * Back from OpenAI or OpenRouter (`/account/models#models=<outcome>&provider=<chatgpt|openrouter>`):
 * says what happened. A first ChatGPT sign-in says what using the plan means.
 */
export function SubscriptionReturn() {
  const t = useTranslations();
  useEffect(() => {
    const back = readReturn(window.location.hash);
    if (!back) return;
    window.history.replaceState(null, "", window.location.pathname);
    if (back.outcome === "welcome" && back.provider === "chatgpt") return useWelcome.setState({ open: true });
    notifications.show({
      message: t(returnMessageKey(back, (k) => t.has(k))),
      color: back.outcome === "connected" ? "accent" : "red",
      closeButtonProps: { "aria-label": t("common.close") },
    });
  }, [t]);
  return null;
}

/** The first-time note about using a ChatGPT plan, over the Models section that shows the plan. */
function PlanWelcome() {
  const t = useTranslations();
  const welcome = useWelcome((s) => s.open);
  const close = () => useWelcome.setState({ open: false });
  const subs = useSubscriptions(welcome);
  return (
    <FormModal opened={welcome} onClose={close} title={t("settings.models.subs.welcome.title")} size="md">
      <div className="flex flex-col gap-3">
        <p className="m-0 text-sm">{t("settings.models.subs.welcome.body")}</p>
        <div className="flex flex-wrap items-center justify-end gap-2">
          {subs.data && (
            <Button
              component="a"
              href={subs.data.chatgpt.usage_url}
              target="_blank"
              rel="noopener noreferrer"
              variant="subtle"
              rightSection={<IconExternalLink size={12} aria-hidden="true" />}
            >
              {t("settings.models.subs.card.manageUsage")}
            </Button>
          )}
          <Button data-autofocus onClick={close}>
            {t("settings.models.subs.welcome.gotIt")}
          </Button>
        </div>
      </div>
    </FormModal>
  );
}
