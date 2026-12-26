"use client";

import { ApiError, unwrap } from "@bragnan/sdk";
import { Button, Loader, PasswordInput } from "@mantine/core";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "next-intl";
import { useParams } from "next/navigation";
import { useEffect, useState } from "react";
import { AuthShell } from "@/components/AuthShell";
import { Brand } from "@/components/BrandMark";
import { GuestLanguage } from "@/components/LanguageSelect";
import { Markdown } from "@/components/Markdown";
import { AnswerValues } from "@/components/answer/context";
import { Outside } from "@/components/answer/outside";
import { api } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";

/** The password was given in this tab: loading the page again does not ask for it. */
const kept = (slug: string) => `bragnan.page.${slug}`;
function passOf(slug: string): string | null {
  try {
    return sessionStorage.getItem(kept(slug));
  } catch {
    return null;
  }
}

/** The page of an app on the web, for people without an account (ADR-0202). */
export default function PublicAppPage() {
  const t = useTranslations();
  const format = useFormatter();
  const { slug } = useParams<{ slug: string }>();
  const [password, setPassword] = useState<string | null>(null);
  const page = useQuery({
    queryKey: ["public-app", slug, password],
    retry: false,
    // Each reading counts as an opening.
    staleTime: Infinity,
    // The question stays on screen while a password is tried.
    placeholderData: (before) => before,
    queryFn: async () => {
      const opened = await unwrap(
        api.POST("/api/v1/shared/app", { body: { slug, password, pass: password ? null : passOf(slug) } }),
      );
      try {
        if (opened.page?.pass) sessionStorage.setItem(kept(slug), opened.page.pass);
      } catch {
        /* it is asked again next time */
      }
      return opened;
    },
  });
  const shown = page.data?.page;
  const title = shown?.title;
  useEffect(() => {
    if (title) document.title = title;
  }, [title]);

  const wrong = page.error ? fieldErrors(page.error, t).password : undefined;
  if (page.isError && !password) {
    const gone = page.error instanceof ApiError && page.error.status === 404;
    return (
      <AuthShell
        title={t("publicApp.title")}
        subtitle={gone ? t("publicApp.gone") : errorMessage(page.error, t)}
      >
        {null}
      </AuthShell>
    );
  }
  if (page.isPending)
    return (
      <main className="grid min-h-dvh place-items-center">
        <Loader size="sm" aria-label={t("publicApp.title")} />
      </main>
    );
  if (!shown)
    return (
      <Locked
        trying={page.isFetching}
        error={page.isError ? (wrong ?? errorMessage(page.error, t)) : undefined}
        onTry={(given) => (given === password ? void page.refetch() : setPassword(given))}
      />
    );
  const at = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "long", timeStyle: "short" });
  return (
    <Outside.Provider value={true}>
      <div className="mx-auto flex min-h-dvh w-full max-w-[860px] flex-col gap-6 px-4 py-6 sm:px-6">
        <header className="flex items-center justify-between gap-3">
          <h1 className="m-0 text-2xl font-medium tracking-[-0.6px] [overflow-wrap:anywhere]" dir="auto">
            {shown.title}
          </h1>
          <GuestLanguage />
        </header>
        <main className="flex-1">
          <article className="app-page">
            <AnswerValues id="" asking={false} written>
              <Markdown views source={shown.markdown} className="answer-text" />
            </AnswerValues>
          </article>
        </main>
        <footer className="flex flex-wrap items-center justify-between gap-3 border-t border-line pt-4 text-xs text-muted">
          <span>
            {shown.read_at
              ? t("publicApp.read", { at: at(shown.read_at) })
              : t("publicApp.updated", { at: at(shown.updated_at) })}{" "}
            {t("publicApp.note")}
          </span>
          <Brand />
        </footer>
      </div>
    </Outside.Provider>
  );
}

function Locked({
  trying,
  error,
  onTry,
}: {
  trying: boolean;
  error: string | undefined;
  onTry: (password: string) => void;
}) {
  const t = useTranslations("publicApp");
  const [password, setPassword] = useState("");
  return (
    <AuthShell title={t("lockedTitle")} subtitle={t("lockedIntro")}>
      <form
        className="flex flex-col gap-4"
        onSubmit={(e) => {
          e.preventDefault();
          if (password) onTry(password);
        }}
      >
        <PasswordInput
          label={t("password")}
          value={password}
          autoFocus
          autoComplete="off"
          maxLength={128}
          error={trying ? undefined : error}
          onChange={(e) => setPassword(e.currentTarget.value)}
        />
        <Button type="submit" fullWidth loading={trying}>
          {t("open")}
        </Button>
      </form>
    </AuthShell>
  );
}
