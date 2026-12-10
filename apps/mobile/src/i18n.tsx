/** Interface language: the person's choice on the instance, otherwise this phone's language. */
import type { ReactNode } from "react";
import { getLocales } from "expo-localization";
import { IntlProvider } from "use-intl";
import { defaultLocale, isLocale, type Locale } from "@bragnan/i18n";
import de from "@bragnan/i18n/messages/mobile/de.json";
import en from "@bragnan/i18n/messages/mobile/en.json";
import es from "@bragnan/i18n/messages/mobile/es.json";
import fr from "@bragnan/i18n/messages/mobile/fr.json";
import it from "@bragnan/i18n/messages/mobile/it.json";

const catalogs: Record<Locale, typeof en> = { en, fr, de, es, it };

export function deviceLocale(): Locale {
  for (const l of getLocales()) if (isLocale(l.languageCode)) return l.languageCode;
  return defaultLocale;
}

export function I18n({ locale, children }: { locale?: string | null; children: ReactNode }) {
  const chosen: Locale = isLocale(locale) ? locale : deviceLocale();
  return (
    <IntlProvider
      locale={chosen}
      messages={catalogs[chosen]}
      timeZone={Intl.DateTimeFormat().resolvedOptions().timeZone}
      onError={() => undefined}
    >
      {children}
    </IntlProvider>
  );
}
