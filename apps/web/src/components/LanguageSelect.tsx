"use client";

import { localeNames, locales, type Locale } from "@bragnan/i18n";
import { DE, ES, FR, GB, IT } from "country-flag-icons/react/3x2";
import { useLocale, useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { setLocaleCookie } from "@/lib/locale";
import { Select, type SelectProps } from "./Select";

/** Drawn flags: many Windows browsers show a flag emoji as two letters. */
const flags = { en: GB, fr: FR, it: IT, es: ES, de: DE } satisfies Record<Locale, typeof GB>;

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
  return (
    <LanguageSelect
      aria-label={t("language")}
      size="xs"
      w={160}
      value={useLocale()}
      onChange={(l) => {
        setLocaleCookie(l);
        router.refresh();
      }}
    />
  );
}
