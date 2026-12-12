"use client";

// The static demo (ADR-0047): before the app asks the API anything, the page loads the recording
// of a demo instance and answers the app's requests from it. Built only when
// NEXT_PUBLIC_BRAGNAN_DEMO is "1"; a real instance never renders this.

import { Center, Loader, Text } from "@mantine/core";
import { install, isDemoData, type AccountName, type DemoData } from "@bragnan/demo";
import { isLocale, negotiateLocale, type Locale } from "@bragnan/i18n";
import {
  NextIntlClientProvider,
  useMessages,
  useTimeZone,
  useTranslations,
  type AbstractIntlMessages,
} from "next-intl";
import { useCallback, useEffect, useRef, useState } from "react";
import { DemoBanner } from "./DemoBanner";

const LOCALE = "bragnan-demo-locale";
const base = process.env.NEXT_PUBLIC_BASE_PATH ?? "";

type Loaded = { data: DemoData; account: AccountName };

async function messagesOf(locale: Locale): Promise<AbstractIntlMessages> {
  return (await import(`@bragnan/i18n/messages/${locale}.json`)).default as AbstractIntlMessages;
}

/** The language kept for the tab, or the browser's. */
function wantedLocale(): Locale {
  const kept = window.sessionStorage.getItem(LOCALE);
  return isLocale(kept) ? kept : negotiateLocale(navigator.languages.join(","));
}

export function DemoGate({ children }: { children: React.ReactNode }) {
  const t = useTranslations("demo");
  const english = useMessages();
  const timeZone = useTimeZone();
  const [loaded, setLoaded] = useState<Loaded | "failed" | null>(null);
  const [intl, setIntl] = useState<{ locale: Locale; messages: AbstractIntlMessages } | null>(null);
  // The demo's answer to an unknown request, in the language shown (read when it answers).
  const reply = useRef(t("unknownReply"));

  const choose = useCallback((locale: Locale) => {
    window.sessionStorage.setItem(LOCALE, locale);
    document.documentElement.lang = locale;
    void messagesOf(locale).then((messages) => {
      const demo = (messages as { demo?: { unknownReply?: string } }).demo;
      if (demo?.unknownReply) reply.current = demo.unknownReply;
      setIntl({ locale, messages });
    });
  }, []);

  useEffect(() => {
    let off: (() => void) | undefined;
    // The page's own fetch: `install` has not replaced it yet.
    fetch(`${base}/demo-data.json`)
      .then((r) => (r.ok ? (r.json() as Promise<unknown>) : Promise.reject(new Error(String(r.status)))))
      .then((data) => {
        if (!isDemoData(data)) throw new Error("not demo data");
        const { api, account } = install(data, { unknownReply: () => reply.current });
        // A language chosen in Settings applies at once (a real instance reloads the page).
        off = api.on((e) => {
          if (e.kind === "locale" && isLocale(e.locale)) choose(e.locale);
        });
        const locale = wantedLocale();
        if (locale !== "en") {
          api.handle("PATCH", new URL("/api/v1/me", window.location.href), JSON.stringify({ locale }));
        }
        setLoaded({ data, account });
      })
      .catch(() => setLoaded("failed"));
    return () => off?.();
  }, [choose]);

  if (loaded === null) {
    return (
      <Center h="100dvh" aria-busy>
        <Loader size="sm" aria-label={t("loading")} />
      </Center>
    );
  }
  if (loaded === "failed") {
    return (
      <Center h="100dvh" p="md">
        <Text c="dimmed" ta="center">
          {t("failed")}
        </Text>
      </Center>
    );
  }
  return (
    <NextIntlClientProvider
      locale={intl?.locale ?? "en"}
      messages={intl?.messages ?? english}
      timeZone={timeZone}
    >
      {children}
      <DemoBanner data={loaded.data} account={loaded.account} />
    </NextIntlClientProvider>
  );
}
