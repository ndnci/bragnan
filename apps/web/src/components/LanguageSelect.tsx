"use client";

import { localeNames, locales, type Locale } from "@bragnan/i18n";
import {
  AM,
  AZ,
  CN,
  DE,
  DK,
  ES,
  FI,
  FR,
  GB,
  GE,
  IN,
  IT,
  JP,
  KR,
  NL,
  NO,
  PT,
  RU,
  SA,
  SE,
  TR,
  UA,
} from "country-flag-icons/react/3x2";
import { useLocale, useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { setLocaleCookie } from "@/lib/locale";
import { Select, type SelectProps } from "./Select";

/** Drawn flags: many Windows browsers show a flag emoji as two letters. */
const flags = {
  en: GB,
  fr: FR,
  es: ES,
  it: IT,
  de: DE,
  nl: NL,
  pt: PT,
  sv: SE,
  da: DK,
  nb: NO,
  fi: FI,
  zh: CN,
  ja: JP,
  ko: KR,
  ar: SA,
  hi: IN,
  az: AZ,
  hy: AM,
  ka: GE,
  tr: TR,
  ru: RU,
  uk: UA,
} satisfies Record<Locale, typeof GB>;

/** The flag beside the name of a language; the name says everything, so it is decorative. */
export function LocaleFlag({ locale }: { locale: Locale }) {
  const Flag = flags[locale];
  return <Flag aria-hidden="true" className="h-3 w-[18px] shrink-0 rounded-[2px]" />;
}

/**
 * The languages of the interface, each in its own name, found by that name or by the name it has in
 * the language being read ("German" finds "Deutsch").
 */
export function LanguageSelect({
  onChange,
  ...props
}: Omit<SelectProps, "data" | "onChange" | "allowDeselect" | "clearable" | "label"> & {
  onChange: (locale: Locale) => void;
}) {
  const t = useTranslations("settings");
  const names = new Intl.DisplayNames([useLocale()], { type: "language" });
  return (
    <Select
      {...props}
      label={props["aria-label"] ? undefined : t("language")}
      data={locales.map((l) => ({
        value: l,
        label: localeNames[l],
        keywords: `${l} ${names.of(l) ?? ""}`,
        icon: <LocaleFlag locale={l} />,
      }))}
      allowDeselect={false}
      onChange={(v) => v && onChange(v as Locale)}
    />
  );
}

/** The language of the pages before someone signs in: kept in a cookie. */
export function GuestLanguage() {
  const t = useTranslations("settings");
  const router = useRouter();
  // What was chosen last, not the language of the page, which follows a moment later: going back to the first one
  // before the page has changed would otherwise be no change at all, and be lost.
  const [chosen, choose] = useState<string>(useLocale());
  return (
    <LanguageSelect
      aria-label={t("language")}
      size="xs"
      w={160}
      value={chosen}
      onChange={(l) => {
        choose(l);
        setLocaleCookie(l);
        router.refresh();
      }}
    />
  );
}
