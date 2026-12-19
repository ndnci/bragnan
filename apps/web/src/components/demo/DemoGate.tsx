"use client";

// The static demo (ADR-0047): before the app asks the API anything, the page loads the recording
// of a demo instance and answers the app's requests from it. Built only when
// NEXT_PUBLIC_BRAGNAN_DEMO is "1"; a real instance never renders this.

import { Center, Loader, Text } from "@mantine/core";
import { notifications, notificationsStore } from "@mantine/notifications";
import { install, isDemoData, type AccountName, type ApiDocument, type DemoData } from "@bragnan/demo";
import { direction, isLocale, negotiateLocale, type Locale } from "@bragnan/i18n";
import {
  NextIntlClientProvider,
  useMessages,
  useTimeZone,
  useTranslations,
  type AbstractIntlMessages,
} from "next-intl";
import { useCallback, useEffect, useRef, useState } from "react";
import { missingFormats } from "@/i18n/browser-formats";
import { DemoBanner } from "./DemoBanner";
import { inLanguage, replyInLanguage, stepInLanguage, type DemoTexts } from "./requests";

const LOCALE = "bragnan-demo-locale";
const base = process.env.NEXT_PUBLIC_BASE_PATH ?? "";

/** The texts the demo says outside of React, in the language shown. */
type Said = {
  demo: DemoTexts & { unknownReply: string };
  errors: { demo: string };
  common: { close: string };
};

type Loaded = { data: DemoData; account: AccountName };

async function messagesOf(locale: Locale): Promise<AbstractIntlMessages> {
  return (await import(`@bragnan/i18n/messages/${locale}.json`)).default as AbstractIntlMessages;
}

/** The API's contract, which the demo answers by. Loaded by the demo's build alone. */
async function contract(): Promise<ApiDocument> {
  if (process.env.NEXT_PUBLIC_BRAGNAN_DEMO !== "1") throw new Error("not the demo");
  return (await import("@bragnan/sdk/openapi.json")).default;
}

/** Says that the demo cannot do this, unless the screen that asked has just said it. */
function sayRefused({ errors, common }: Said) {
  setTimeout(() => {
    if (notificationsStore.getState().notifications.some((n) => n.message === errors.demo)) return;
    notifications.show({
      message: errors.demo,
      color: "yellow",
      closeButtonProps: { "aria-label": common.close },
    });
  }, 100);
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
  // What the demo says, in the language shown (read when it answers).
  const source = english as unknown as Said;
  const said = useRef(source);

  const choose = useCallback(async (locale: Locale) => {
    window.sessionStorage.setItem(LOCALE, locale);
    const [messages] = await Promise.all([messagesOf(locale), missingFormats(locale)]);
    document.documentElement.lang = locale;
    document.documentElement.dir = direction(locale);
    said.current = messages as unknown as Said;
    setIntl({ locale, messages });
  }, []);

  useEffect(() => {
    let off: (() => void) | undefined;
    // The page's own fetch: `install` has not replaced it yet.
    const recording = fetch(`${base}/demo-data.json`).then((r) =>
      r.ok ? (r.json() as Promise<unknown>) : Promise.reject(new Error(String(r.status))),
    );
    Promise.all([recording, contract()])
      .then(async ([data, document]) => {
        if (!isDemoData(data)) throw new Error("not demo data");
        const { api, account } = install(data, {
          contract: document,
          unknownReply: () => said.current.demo.unknownReply,
          recordedRequest: (text) => inLanguage(text, said.current.demo, source.demo),
          translatedReply: (content) => replyInLanguage(content, source.demo, said.current.demo),
          translatedStep: (step) => stepInLanguage(step, source.demo, said.current.demo),
        });
        // A language chosen in Settings applies at once (a real instance reloads the page).
        off = api.on((e) => {
          if (e.kind === "refused") sayRefused(said.current);
          else if (isLocale(e.locale)) void choose(e.locale);
        });
        const locale = wantedLocale();
        if (locale !== "en") {
          api.handle("PATCH", new URL("/api/v1/me", window.location.href), JSON.stringify({ locale }));
          // Nothing is shown, or can be asked, in English meanwhile.
          await choose(locale);
        }
        setLoaded({ data, account });
      })
      .catch(() => setLoaded("failed"));
    return () => off?.();
  }, [choose, source]);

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
      <DemoBanner data={loaded.data} account={loaded.account} english={source.demo} />
    </NextIntlClientProvider>
  );
}
