/** Interface language: the person's choice on the instance, otherwise the browser's. */
import type { ReactNode } from "react";
import { browser } from "wxt/browser";
import { IntlProvider } from "use-intl";
import { defaultLocale, isLocale, type Locale } from "@bragnan/i18n";
import de from "@bragnan/i18n/messages/extension/de.json";
import en from "@bragnan/i18n/messages/extension/en.json";
import es from "@bragnan/i18n/messages/extension/es.json";
import fr from "@bragnan/i18n/messages/extension/fr.json";
import it from "@bragnan/i18n/messages/extension/it.json";

const catalogs: Record<Locale, typeof en> = { en, fr, de, es, it };

function browserLocale(): Locale {
  const lang = browser.i18n.getUILanguage().split("-")[0];
  return isLocale(lang) ? lang : defaultLocale;
}

export function I18n({ locale, children }: { locale?: string | null; children: ReactNode }) {
  const chosen: Locale = isLocale(locale) ? locale : browserLocale();
  document.documentElement.lang = chosen;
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
