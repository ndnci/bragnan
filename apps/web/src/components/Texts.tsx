"use client";

import type { Locale } from "@bragnan/i18n";
import { withLimits } from "@bragnan/i18n/limits";
import { NextIntlClientProvider, type AbstractIntlMessages } from "next-intl";
import { use, useLayoutEffect, type ReactNode } from "react";
import { takeEarly } from "@/lib/early";
import { persevere } from "@/lib/persevere";

const kept = new Map<Locale, Promise<AbstractIntlMessages>>();

function textsOf(locale: Locale): Promise<AbstractIntlMessages> {
  let texts = kept.get(locale);
  if (!texts) {
    texts = persevere(() => import(`@bragnan/i18n/messages/${locale}.json`)).then((m) =>
      withLimits(m.default as AbstractIntlMessages, locale),
    );
    kept.set(locale, texts);
  }
  return texts;
}

/**
 * The texts of the app, from a file that the browser keeps until the next version. Inside the page,
 * they were most of it, and came again each time the app was opened. The server writes the page with them all
 * the same; until the browser has them, the page stays as the server wrote it.
 */
export function Texts({
  locale,
  timeZone,
  children,
}: {
  locale: Locale;
  timeZone: string;
  children: ReactNode;
}) {
  const messages = use(textsOf(locale));
  // The page is shown before it answers, and what was typed meanwhile counts.
  useLayoutEffect(takeEarly, []);
  return (
    <NextIntlClientProvider locale={locale} timeZone={timeZone} messages={messages}>
      {children}
    </NextIntlClientProvider>
  );
}
