"use client";

import { ApiError } from "@bragnan/sdk";
import { Button, Loader, PasswordInput } from "@mantine/core";
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useEffect, useState, type ReactNode } from "react";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { AuthShell } from "./AuthShell";

/** The password was given in this tab: loading the page again does not ask for it. */
const kept = (slug: string) => `bragnan.page.${slug}`;
function passOf(slug: string): string | null {
  try {
    return sessionStorage.getItem(kept(slug));
  } catch {
    return null;
  }
}

export interface Key {
  slug: string;
  password: string | null;
  pass: string | null;
}

/** What is on the web behind an address, and behind a password when it has one: a page (ADR-0270), an app (ADR-0202). */
export function PublicDoor<T extends { pass?: string | null }>({
  slug,
  what,
  open,
  titleOf,
  children,
}: {
  slug: string;
  /** Which kind of thing, for what is kept of the reading. */
  what: string;
  /** Nothing is read while it asks for its password. */
  open: (key: Key) => Promise<T | null | undefined>;
  titleOf: (page: T) => string;
  children: (page: T) => ReactNode;
}) {
  const t = useTranslations();
  const [password, setPassword] = useState<string | null>(null);
  const page = useQuery({
    queryKey: [what, slug, password],
    retry: false,
    // Each reading counts as an opening.
    staleTime: Infinity,
    // The question stays on screen while a password is tried.
    placeholderData: (before) => before,
    queryFn: async () => {
      const opened = (await open({ slug, password, pass: password ? null : passOf(slug) })) ?? null;
      try {
        if (opened?.pass) sessionStorage.setItem(kept(slug), opened.pass);
      } catch {
        /* it is asked again next time */
      }
      return { opened };
    },
  });
  const shown = page.data?.opened;
  const title = shown && titleOf(shown);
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
  return children(shown);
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
